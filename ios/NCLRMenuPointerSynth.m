#import "NCLRMenuPointerSynth.h"
#import "NCLRCGPointShim.h"
#import <math.h>

#if !TARGET_OS_IPHONE
// The shim's implementation lives here: the host tests compile this file,
// and one definition keeps the test binary from duplicating symbols.
@implementation NSValue (CGPointShim)
+ (NSValue *)valueWithCGPoint:(CGPoint)point {
    return [NSValue valueWithBytes:&point objCType:@encode(CGPoint)];
}
- (CGPoint)CGPointValue {
    CGPoint point;
    [self getValue:&point];
    return point;
}
@end
#endif

/// The pointer buttons' side and their gap, in view points. The engine's
/// constants live in GUI units and multiply by the game's GUI scale; the
/// native pair is a native-UI surface, so it uses the same shapes in points.
static const CGFloat SideMax = 24.0;
static const CGFloat SideMin = 16.0;
static const CGFloat ButtonGap = 8.0;
/// How long a finger rests before its tap turns into a right click.
static const NSTimeInterval RightClickHold = 0.5;
/// How far a finger may wander before its tap stops counting as one.
static const CGFloat DragSlop = 3.0;
/// Wheel travel per point of vertical drag, matching the engine's `/ 9.0`.
static const CGFloat WheelDivisor = 9.0;
/// RML's double tap window and travel: a second tap close in time and place
/// enters a held left-button drag.
static const NSTimeInterval DoubleTapWindow = 0.26;
static const CGFloat DoubleTapSlop = 24.0;
/// Two fingers that land and lift together without wheeling right-click.
static const NSTimeInterval TwoFingerTapWindow = 0.30;

/// The class extension gives the action factory its setters; the public
/// interface keeps them readonly.
@interface NCLRMenuPointerAction ()
@property (nonatomic, readwrite) CGPoint point;
@property (nonatomic, readwrite) NSInteger button;
@property (nonatomic, readwrite, getter=isDown) BOOL down;
@property (nonatomic, readwrite) CGFloat lines;
@end

@implementation NCLRMenuPointerAction
- (instancetype)initWithType:(NCLRMenuPointerActionType)type {
    if (!(self = [super init])) return nil;
    _type = type;
    return self;
}
@end

/// One finger the pointer tracks: where it is, where it started, whether it
/// became a drag, and which button it holds.
@interface NCLRMenuPointerContact : NSObject
@property (nonatomic, assign) CGPoint point;
@property (nonatomic, assign) CGPoint origin;
@property (nonatomic, assign) NSTimeInterval since;
@property (nonatomic, assign) BOOL dragged;
/// 0 left, 1 right, or -1 for a plain cursor finger.
@property (nonatomic, assign) NSInteger button;
/// The one-time right click already went out from `tick`.
@property (nonatomic, assign) BOOL rightSent;
/// A second finger joined this gesture: its owner cannot left-click alone.
@property (nonatomic, assign) BOOL multitouch;
/// The second finger emitted a wheel action, so this is not a two-finger tap.
@property (nonatomic, assign) BOOL wheelSent;
/// A double tap started a held left-button drag.
@property (nonatomic, assign) BOOL dragHold;
@end

@implementation NCLRMenuPointerContact
@end

@interface NCLRMenuPointerSynth () {
    NSMutableDictionary<NSNumber *, NCLRMenuPointerContact *> *_contacts;
    NSNumber *_owner;
    NSNumber *_secondary;
    BOOL _scrolling;
    NSTimeInterval _lastTapTime;
    CGPoint _lastTapPoint;
    BOOL _hasLastTap;
}
@end

@implementation NCLRMenuPointerSynth

- (instancetype)init {
    if (!(self = [super init])) return nil;
    _contacts = [NSMutableDictionary dictionary];
    _speed = 1.0;
    _pairScale = 1.0;
    return self;
}

#pragma mark Geometry

/// The pair's button side: the engine's shape, clamped by the viewport and
/// multiplied by the player's size multiplier.
- (CGFloat)side {
    CGFloat height = self.viewport.height;
    if (!(height > 0)) height = 1.0;
    CGFloat side = MIN(SideMax, height / 4.0);
    side = MAX(side, SideMin);
    CGFloat scale = isfinite(self.pairScale) ? self.pairScale : 1.0;
    return side * MIN(2.0, MAX(0.5, scale));
}

- (CGFloat)pairWidth {
    return self.side * 2.0 + ButtonGap;
}

/// A button centred on `centre` (fractions of the screen), kept fully on screen.
static CGRect Centred(CGRect rect, CGPoint centre, CGSize size) {
    CGFloat x = centre.x * size.width - rect.size.width / 2.0;
    CGFloat y = centre.y * size.height - rect.size.height / 2.0;
    x = MIN(MAX(x, 0.0), MAX(size.width - rect.size.width, 0.0));
    y = MIN(MAX(y, 0.0), MAX(size.height - rect.size.height, 0.0));
    return CGRectMake(x, y, rect.size.width, rect.size.height);
}

/// The pair's top-left corner for the default (or saved) place, kept whole on
/// screen. The engine keeps an 18 pt top margin where its grip strip used to
/// sit; the native pair keeps it so old saved places stay inside.
- (CGPoint)origin {
    CGSize size = self.viewport;
    if (!(size.width > 0)) size.width = 1.0;
    if (!(size.height > 0)) size.height = 1.0;
    CGPoint origin;
    NSValue *offset = self.offset;
    if (offset) {
        CGPoint point = offset.CGPointValue;
        if (isfinite(point.x) && isfinite(point.y)) {
            origin = CGPointMake(point.x * size.width, point.y * size.height);
        } else {
            origin = CGPointZero;
        }
    } else {
        origin = CGPointMake(size.width - self.pairWidth - 8.0, size.height * 0.42);
    }
    CGFloat left = 2.0;
    CGFloat right = MAX(size.width - self.pairWidth - 2.0, left);
    CGFloat top = 18.0;
    CGFloat bottom = MAX(size.height - self.side - 2.0, top);
    origin.x = isfinite(origin.x) ? MIN(MAX(origin.x, left), right) : left;
    origin.y = isfinite(origin.y) ? MIN(MAX(origin.y, top), bottom) : top;
    return origin;
}

- (CGRect)leftButtonFrame {
    CGSize size = self.viewport;
    CGFloat side = self.side;
    CGRect left = CGRectMake(self.origin.x, self.origin.y, side, side);
    NSValue *centre = self.leftCentre;
    if ([centre isKindOfClass:NSValue.class]) {
        left = Centred(left, centre.CGPointValue, size);
    }
    return left;
}

- (CGRect)rightButtonFrame {
    CGSize size = self.viewport;
    CGFloat side = self.side;
    CGRect right = CGRectMake(self.origin.x + side + ButtonGap, self.origin.y, side, side);
    NSValue *centre = self.rightCentre;
    if ([centre isKindOfClass:NSValue.class]) {
        right = Centred(right, centre.CGPointValue, size);
    }
    return right;
}

static BOOL Contains(CGRect rect, CGPoint point) {
    return point.x >= rect.origin.x && point.x < rect.origin.x + rect.size.width
        && point.y >= rect.origin.y && point.y < rect.origin.y + rect.size.height;
}

#pragma mark Contacts

- (NSArray<NCLRMenuPointerAction *> *)touch:(NSUInteger)identifier
                                      phase:(NCLRMenuPointerPhase)phase
                                      point:(CGPoint)point
                                       time:(NSTimeInterval)time {
    NSNumber *key = @(identifier);
    NSMutableArray<NCLRMenuPointerAction *> *output = [NSMutableArray array];
    NCLRMenuPointerContact *contact = _contacts[key];

    if (phase == NCLRMenuPointerPhaseStart) {
        if (contact) return @[]; // A second touch with one identifier says nothing.
        contact = [NCLRMenuPointerContact new];
        contact.point = point;
        contact.origin = point;
        contact.since = time;
        CGRect left = self.leftButtonFrame;
        CGRect right = self.rightButtonFrame;
        NSInteger button = Contains(left, point) ? 0 : Contains(right, point) ? 1 : -1;
        if (button >= 0) {
            // A second finger on a button another finger holds is swallowed.
            for (NCLRMenuPointerContact *held in _contacts.allValues) {
                if (held.button == button) return @[];
            }
            NCLRMenuPointerAction *down = [[NCLRMenuPointerAction alloc]
                initWithType:NCLRMenuPointerActionButton];
            down.button = button;
            down.down = YES;
            [output addObject:down];
        } else if (_owner == nil && !_scrolling) {
            _owner = key;
            // RML's double-tap-and-hold drag: a second tap soon after the
            // first, close enough to be the same gesture, presses the left
            // button now and keeps it down until this finger lifts.
            if (_hasLastTap && time - _lastTapTime <= DoubleTapWindow
                && hypot(point.x - _lastTapPoint.x, point.y - _lastTapPoint.y) <= DoubleTapSlop) {
                _hasLastTap = NO;
                contact.dragHold = YES;
                NCLRMenuPointerAction *down = [[NCLRMenuPointerAction alloc]
                    initWithType:NCLRMenuPointerActionButton];
                down.button = 0;
                down.down = YES;
                [output addObject:down];
            }
        } else if (_secondary == nil) {
            _secondary = key;
            _scrolling = YES;
            NCLRMenuPointerContact *ownerContact = _contacts[_owner];
            ownerContact.dragged = YES;
            ownerContact.multitouch = YES;
        }
        contact.button = button;
        _contacts[key] = contact;
        return output;
    }

    if (!contact) return @[];

    if (phase == NCLRMenuPointerPhaseMove) {
        CGFloat dx = point.x - contact.point.x;
        CGFloat dy = point.y - contact.point.y;
        contact.point = point;
        if (contact.button >= 0) return @[];
        if ([_secondary isEqualToNumber:key]) {
            if (fabs(dy) > 0.01) contact.wheelSent = YES;
            NCLRMenuPointerAction *wheel = [[NCLRMenuPointerAction alloc]
                initWithType:NCLRMenuPointerActionWheel];
            wheel.lines = -dy / WheelDivisor;
            [output addObject:wheel];
        } else if ([_owner isEqualToNumber:key] && !_scrolling) {
            CGFloat travel = hypot(point.x - contact.origin.x, point.y - contact.origin.y);
            contact.dragged |= travel > DragSlop;
            CGFloat speed = isfinite(self.speed) ? MIN(10.0, MAX(0.5, self.speed)) : 1.0;
            CGSize size = self.viewport;
            if (!(size.width > 0)) size.width = 1.0;
            if (!(size.height > 0)) size.height = 1.0;
            if (!self.cursorValid) {
                self.cursor = CGPointMake(size.width / 2.0, size.height / 2.0);
                self.cursorValid = YES;
            }
            CGPoint moved = CGPointMake(
                MIN(MAX(self.cursor.x + dx * speed, 0.0), MAX(size.width - 1.0, 0.0)),
                MIN(MAX(self.cursor.y + dy * speed, 0.0), MAX(size.height - 1.0, 0.0)));
            self.cursor = moved;
            NCLRMenuPointerAction *cursor = [[NCLRMenuPointerAction alloc]
                initWithType:NCLRMenuPointerActionCursor];
            cursor.point = moved;
            [output addObject:cursor];
        }
        return output;
    }

    // End or Cancel.
    NCLRMenuPointerContact *ownerContact = _contacts[_owner];
    if ([_secondary isEqualToNumber:key] && phase == NCLRMenuPointerPhaseEnd
        && !contact.wheelSent && time - contact.since <= TwoFingerTapWindow
        && ownerContact && !ownerContact.rightSent) {
        // RML's two-finger tap: two fingers that land and lift together
        // without wheeling right-click once, and the owner's own tap does
        // not become a left click.
        NCLRMenuPointerAction *down = [[NCLRMenuPointerAction alloc]
            initWithType:NCLRMenuPointerActionButton];
        down.button = 1;
        down.down = YES;
        NCLRMenuPointerAction *up = [[NCLRMenuPointerAction alloc]
            initWithType:NCLRMenuPointerActionButton];
        up.button = 1;
        up.down = NO;
        [output addObjectsFromArray:@[down, up]];
        ownerContact.rightSent = YES;
        _hasLastTap = NO;
    } else if (contact.button >= 0) {
        NCLRMenuPointerAction *up = [[NCLRMenuPointerAction alloc]
            initWithType:NCLRMenuPointerActionButton];
        up.button = contact.button;
        up.down = NO;
        [output addObject:up];
    } else if ([_owner isEqualToNumber:key] && contact.dragHold) {
        // The double-tap drag's release: no trailing click.
        NCLRMenuPointerAction *up = [[NCLRMenuPointerAction alloc]
            initWithType:NCLRMenuPointerActionButton];
        up.button = 0;
        up.down = NO;
        [output addObject:up];
    } else if (phase == NCLRMenuPointerPhaseEnd && [_owner isEqualToNumber:key]
               && !_scrolling && !contact.dragged && !contact.multitouch && !contact.rightSent) {
        // A still tap clicks: short is left, a 0.5 s rest is right.
        NSInteger button = time - contact.since >= RightClickHold ? 1 : 0;
        NCLRMenuPointerAction *down = [[NCLRMenuPointerAction alloc]
            initWithType:NCLRMenuPointerActionButton];
        down.button = button;
        down.down = YES;
        NCLRMenuPointerAction *up = [[NCLRMenuPointerAction alloc]
            initWithType:NCLRMenuPointerActionButton];
        up.button = button;
        up.down = NO;
        [output addObjectsFromArray:@[down, up]];
        if (button == 0) {
            _lastTapTime = time;
            _lastTapPoint = point;
            _hasLastTap = YES;
        } else {
            _hasLastTap = NO;
        }
    }
    [_contacts removeObjectForKey:key];
    if ([_owner isEqualToNumber:key]) _owner = nil;
    if ([_secondary isEqualToNumber:key]) {
        _secondary = nil;
        _scrolling = NO;
    }
    if (_contacts.count == 0) {
        // The last finger left: a fresh drag starts from no owner again.
        _owner = nil;
        _secondary = nil;
        _scrolling = NO;
    }
    return output;
}

- (NSArray<NCLRMenuPointerAction *> *)tick:(NSTimeInterval)time {
    if (_scrolling) return @[];
    NCLRMenuPointerContact *contact = _contacts[_owner];
    if (!contact || contact.button >= 0 || contact.dragged || contact.rightSent
        || contact.dragHold || contact.multitouch) return @[];
    if (time - contact.since < RightClickHold) return @[];
    contact.rightSent = YES;
    NCLRMenuPointerAction *down = [[NCLRMenuPointerAction alloc]
        initWithType:NCLRMenuPointerActionButton];
    down.button = 1;
    down.down = YES;
    NCLRMenuPointerAction *up = [[NCLRMenuPointerAction alloc]
        initWithType:NCLRMenuPointerActionButton];
    up.button = 1;
    up.down = NO;
    return @[down, up];
}

- (NSArray<NCLRMenuPointerAction *> *)reset {
    NSMutableArray<NCLRMenuPointerAction *> *output = [NSMutableArray array];
    for (NCLRMenuPointerContact *contact in _contacts.allValues) {
        if (contact.button >= 0) {
            NCLRMenuPointerAction *up = [[NCLRMenuPointerAction alloc]
                initWithType:NCLRMenuPointerActionButton];
            up.button = contact.button;
            up.down = NO;
            [output addObject:up];
        }
    }
    [_contacts removeAllObjects];
    _hasLastTap = NO;
    _owner = nil;
    _secondary = nil;
    _scrolling = NO;
    return output;
}

- (NSSet<NSNumber *> *)pressedButtons {
    NSMutableSet<NSNumber *> *pressed = [NSMutableSet set];
    for (NCLRMenuPointerContact *contact in _contacts.allValues) {
        if (contact.button >= 0) [pressed addObject:@(contact.button)];
    }
    return pressed;
}

- (NSUInteger)activeContactCount {
    return _contacts.count;
}

- (BOOL)ownsTouch:(NSUInteger)identifier {
    return _contacts[@(identifier)] != nil;
}

@end
