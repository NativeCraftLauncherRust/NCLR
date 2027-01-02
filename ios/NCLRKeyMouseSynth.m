#import "NCLRKeyMouseSynth.h"

#import <math.h>
#import <string.h>
#import <TargetConditionals.h>

// `CGRectValue` is a UIKit category on iOS and `rectValue` is AppKit-only on
// macOS. `NSValue`'s type-erased getter works on both, keeping this core free
// of UIKit so the same tests run on a Mac.
static CGRect NCLR_NSVALUE_CGRECT(NSValue *value) {
    CGRect rect = CGRectZero;
    [value getValue:&rect size:sizeof(rect)];
    return rect;
}

NS_ASSUME_NONNULL_BEGIN

// The USB HID Keyboard/Keypad page usages the launcher's key picker can name.
// This is the same neutral vocabulary a hardware keyboard delivers through
// UIKit; the synth never invents game-specific actions for standard keys.
enum {
    NCLRHIDKeyA = 0x04, NCLRHIDKeyZ = 0x1D,
    NCLRHIDKey1 = 0x1E, NCLRHIDKey0 = 0x27,
    NCLRHIDEnter = 0x28, NCLRHIDEscape = 0x29, NCLRHIDBackspace = 0x2A,
    NCLRHIDTab = 0x2B, NCLRHIDSpace = 0x2C,
    NCLRHIDF1 = 0x3A, NCLRHIDF12 = 0x45,
    NCLRHIDRightArrow = 0x4F, NCLRHIDLeftArrow = 0x50,
    NCLRHIDDownArrow = 0x51, NCLRHIDUpArrow = 0x52,
    NCLRHIDLeftControl = 0xE0, NCLRHIDLeftShift = 0xE1,
    NCLRHIDLeftAlt = 0xE2, NCLRHIDLeftGUI = 0xE3,
    NCLRHIDRightControl = 0xE4, NCLRHIDRightShift = 0xE5,
    NCLRHIDRightAlt = 0xE6, NCLRHIDRightGUI = 0xE7,
};

static NSString *NCLRNormalizedKeyName(NSString *value) {
    NSString *lower = value.lowercaseString;
    NSCharacterSet *junk = [NSCharacterSet characterSetWithCharactersInString:@"._- "];
    return [[lower componentsSeparatedByCharactersInSet:junk] componentsJoinedByString:@""];
}

static int NCLRMouseButtonForKeyName(NSString *value) {
    NSString *key = NCLRNormalizedKeyName(value);
    if ([key isEqualToString:@"mouseleft"] || [key isEqualToString:@"leftmouse"] ||
        [key isEqualToString:@"lmb"]) return 0;
    if ([key isEqualToString:@"mouseright"] || [key isEqualToString:@"rightmouse"] ||
        [key isEqualToString:@"rmb"]) return 1;
    if ([key isEqualToString:@"mousemiddle"] || [key isEqualToString:@"middlemouse"] ||
        [key isEqualToString:@"mmb"]) return 2;
    return -1;
}

static BOOL NCLRIsKeyboardName(NSString *value) {
    NSString *key = NCLRNormalizedKeyName(value);
    return [key isEqualToString:@"keyboard"] || [key isEqualToString:@"ime"] ||
        [key isEqualToString:@"软键盘"];
}

static uint16_t NCLRUsageForNormalizedKey(NSString *key) {
    if (key.length == 1) {
        unichar c = [key characterAtIndex:0];
        if (c >= 'a' && c <= 'z') return (uint16_t)(NCLRHIDKeyA + (c - 'a'));
        if (c >= '1' && c <= '9') return (uint16_t)(NCLRHIDKey1 + (c - '1'));
        if (c == '0') return NCLRHIDKey0;
        switch (c) {
            case '-': return 0x2D; case '=': return 0x2E;
            case '[': return 0x2F; case ']': return 0x30; case '\\': return 0x31;
            case ';': return 0x33; case '\'': return 0x34; case '`': return 0x35;
            case ',': return 0x36; case '.': return 0x37; case '/': return 0x38;
            default: break;
        }
    }
    static NSDictionary<NSString *, NSNumber *> *named;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        named = @{
            @"esc": @0x29, @"escape": @0x29,
            @"enter": @0x28, @"return": @0x28,
            @"backspace": @0x2A, @"delete": @0x4C, @"del": @0x4C,
            @"tab": @0x2B, @"space": @0x2C,
            @"insert": @0x49, @"ins": @0x49,
            @"home": @0x4A, @"end": @0x4D,
            @"pageup": @0x4B, @"pgup": @0x4B,
            @"pagedown": @0x4E, @"pgdn": @0x4E,
            @"arrowup": @0x52, @"uparrow": @0x52,
            @"arrowdown": @0x51, @"downarrow": @0x51,
            @"arrowleft": @0x50, @"leftarrow": @0x50,
            @"arrowright": @0x4F, @"rightarrow": @0x4F,
            @"capslock": @0x39, @"caps": @0x39,
            @"printscreen": @0x46, @"prtsc": @0x46,
            @"scrolllock": @0x47, @"scrllk": @0x47,
            @"pause": @0x48,
            @"minus": @0x2D, @"equal": @0x2E,
            @"leftbracket": @0x2F, @"rightbracket": @0x30,
            @"backslash": @0x31, @"semicolon": @0x33,
            @"apostrophe": @0x34, @"quote": @0x34, @"graveaccent": @0x35,
            @"backquote": @0x35, @"comma": @0x36, @"period": @0x37, @"slash": @0x38,
            @"shift": @0xE1, @"leftshift": @0xE1, @"rightshift": @0xE5,
            @"ctrl": @0xE0, @"control": @0xE0, @"leftcontrol": @0xE0,
            @"leftctrl": @0xE0, @"rightcontrol": @0xE4, @"rightctrl": @0xE4,
            @"alt": @0xE2, @"option": @0xE2, @"leftalt": @0xE2,
            @"rightalt": @0xE6, @"rightoption": @0xE6,
            @"win": @0xE3, @"leftwin": @0xE3, @"cmd": @0xE3,
            @"command": @0xE3, @"super": @0xE3, @"leftgui": @0xE3,
            @"rightwin": @0xE7, @"rightgui": @0xE7,
            @"menul": @0x65, @"contextmenu": @0x65,
            @"numlock": @0x53, @"num": @0x53,
            @"keypaddivide": @0x54, @"keypadsla": @0x55, @"keypadmultiply": @0x55,
            @"keypadsubtract": @0x56, @"keypadadd": @0x57, @"keypadenter": @0x58,
            @"keypad1": @0x59, @"keypad2": @0x5A, @"keypad3": @0x5B,
            @"keypad4": @0x5C, @"keypad5": @0x5D, @"keypad6": @0x5E,
            @"keypad7": @0x5F, @"keypad8": @0x60, @"keypad9": @0x61,
            @"keypad0": @0x62, @"keypadperiod": @0x63,
            // Common aliases from the launcher's keycap picker and RML layouts.
            @"up": @0x52, @"down": @0x51, @"left": @0x50, @"right": @0x4F,
            @"lshift": @0xE1, @"rshift": @0xE5,
            @"lctrl": @0xE0, @"rctrl": @0xE4,
            @"lalt": @0xE2, @"ralt": @0xE6,
            @"lwin": @0xE3, @"rwin": @0xE7,
            @"spacebar": @0x2C, @"backtick": @0x35,
            @"menu": @0x65, @"apps": @0x65,
            @"keypadcomma": @0x85,
            @"keypadplus": @0x57, @"keypadminus": @0x56,
            @"keypadstar": @0x55,
            @"f13": @0x68, @"f14": @0x69, @"f15": @0x6A,
            @"f16": @0x6B, @"f17": @0x6C, @"f18": @0x6D,
            @"f19": @0x6E, @"f20": @0x6F, @"f21": @0x70,
            @"f22": @0x71, @"f23": @0x72, @"f24": @0x73,
        };
    });
    NSNumber *usage = named[key];
    if (usage) return usage.unsignedShortValue;
    if ([key hasPrefix:@"f"]) {
        NSInteger number = [[key substringFromIndex:1] integerValue];
        if (number >= 1 && number <= 24 && key.length <= 3) {
            return (uint16_t)(NCLRHIDF1 + number - 1);
        }
    }
    return 0;
}

@implementation NCLRKeyMouseEvent
+ (instancetype)keyWithUsage:(uint16_t)usage down:(BOOL)down repeat:(BOOL)repeat {
    NCLRKeyMouseEvent *event = [NCLRKeyMouseEvent new];
    event->_type = NCLRKeyMouseEventKey;
    event->_usage = usage;
    event->_down = down;
    event->_repeat = repeat;
    return event;
}
+ (instancetype)mouseButton:(NSInteger)button down:(BOOL)down {
    NCLRKeyMouseEvent *event = [NCLRKeyMouseEvent new];
    event->_type = NCLRKeyMouseEventMouseButton;
    event->_button = button;
    event->_down = down;
    return event;
}
+ (instancetype)mouseMoveToPoint:(CGPoint)point {
    NCLRKeyMouseEvent *event = [NCLRKeyMouseEvent new];
    event->_type = NCLRKeyMouseEventMouseMove;
    event->_point = point;
    return event;
}
+ (instancetype)lookDX:(CGFloat)dx dy:(CGFloat)dy {
    NCLRKeyMouseEvent *event = [NCLRKeyMouseEvent new];
    event->_type = NCLRKeyMouseEventLook;
    event->_dx = dx;
    event->_dy = dy;
    return event;
}
+ (instancetype)scrollDX:(CGFloat)dx dy:(CGFloat)dy {
    NCLRKeyMouseEvent *event = [NCLRKeyMouseEvent new];
    event->_type = NCLRKeyMouseEventScroll;
    event->_dx = dx;
    event->_dy = dy;
    return event;
}
+ (instancetype)keyboardEvent {
    NCLRKeyMouseEvent *event = [NCLRKeyMouseEvent new];
    event->_type = NCLRKeyMouseEventKeyboard;
    return event;
}
@end

typedef NS_ENUM(NSInteger, NCLRKeyMouseRole) {
    NCLRKeyMouseRoleControl,
    NCLRKeyMouseRoleMove,
    NCLRKeyMouseRoleLook,
    NCLRKeyMouseRoleDirect,
};

@interface NCLRKeyMouseBinding : NSObject
@property (nonatomic, copy) NSString *identifier;
@property (nonatomic) NSInteger index;
@property (nonatomic) CGRect frame;
@property (nonatomic, copy) NSArray<NSNumber *> *usages;
@property (nonatomic) NSInteger mouseButton; // -1 unless a mouse button
@property (nonatomic) BOOL keyboard;         // asks the shell for the text view
@property (nonatomic, copy) NSString *trigger; // tap / hold (latch) / repeat
@property (nonatomic) BOOL swipe;
@property (nonatomic) NSTimeInterval repeatInterval;
@end

@implementation NCLRKeyMouseBinding
@end

@interface NCLRKeyMouseContact : NSObject
@property (nonatomic) NSUInteger identifier;
@property (nonatomic) NCLRKeyMouseRole role;
@property (nonatomic) NSInteger bindingIndex; // -1 for look/direct
@property (nonatomic) CGPoint start;
@property (nonatomic) CGPoint last;
@property (nonatomic) CGPoint current;
@property (nonatomic) NSTimeInterval startTime;
@property (nonatomic) NSTimeInterval nextRepeat;
@property (nonatomic) BOOL moved;
@property (nonatomic) BOOL holding;    // look-hold has sent mouse-left down
@property (nonatomic) BOOL holdingRight; // second finger holds mouse-right
@property (nonatomic) BOOL latchedHere;
@property (nonatomic) BOOL directActive;
@property (nonatomic) BOOL keyboardSent;
@end

@implementation NCLRKeyMouseContact
@end

@interface NCLRKeyMouseSynth () {
    NSArray<NSDictionary<NSString *, id> *> *_controls;
    NSMutableArray<NCLRKeyMouseBinding *> *_bindings;
    NSMutableDictionary<NSNumber *, NCLRKeyMouseContact *> *_contacts;
    NSMutableDictionary<NSNumber *, NSNumber *> *_keyCounts;
    NSMutableDictionary<NSNumber *, NSNumber *> *_mouseCounts;
    BOOL _pinchActive;
    CGFloat _pinchDistance;
    NSTimeInterval _lastForwardTapTime;
    BOOL _hasForwardTap;
    BOOL _sprintLatched;
    NSMutableSet<NSNumber *> *_joystickUsages;
    NSMutableDictionary<NSNumber *, NCLRKeyMouseBinding *> *_latched;
    NSNumber *_moveTouch;
    NSNumber *_moveBindingIndex;
    CGPoint _movePoint;
    NSNumber *_directTouch;
    NSTimeInterval _lastNow;
}
@property (nonatomic, copy, readwrite) NSString *movement;
@property (nonatomic, copy, readwrite) NSString *interaction;
@end

@implementation NCLRKeyMouseSynth

- (instancetype)initWithControls:(NSArray<NSDictionary<NSString *, id> *> *)controls
                        movement:(NSString *)movement
                     interaction:(NSString *)interaction {
    self = [super init];
    if (!self) return nil;
    _movement = [movement copy] ?: @"dpad";
    _interaction = [interaction copy] ?: @"crosshair";
    _controls = [controls copy] ?: @[];
    _bindings = [NSMutableArray array];
    _contacts = [NSMutableDictionary dictionary];
    _keyCounts = [NSMutableDictionary dictionary];
    _mouseCounts = [NSMutableDictionary dictionary];
    _joystickUsages = [NSMutableSet set];
    _latched = [NSMutableDictionary dictionary];
    _movePoint = CGPointMake(NAN, NAN);
    [self loadBindings];
    return self;
}

+ (uint16_t)usageForKeyName:(NSString *)name {
    if (![name isKindOfClass:NSString.class] || name.length == 0) return 0;
    return NCLRUsageForNormalizedKey(NCLRNormalizedKeyName(name));
}

- (NSArray<NSDictionary<NSString *, id> *> *)controls {
    return _controls;
}

- (NSUInteger)activeContactCount {
    return _contacts.count;
}

- (BOOL)ownsTouch:(NSUInteger)identifier {
    return _contacts[@(identifier)] != nil;
}

- (CGPoint)joystickThumbPoint {
    return _moveTouch ? _movePoint : CGPointMake(NAN, NAN);
}

- (NSSet<NSString *> *)pressedControlIdentifiers {
    NSMutableSet<NSString *> *ids = [NSMutableSet set];
    for (NCLRKeyMouseContact *contact in _contacts.allValues) {
        if (contact.bindingIndex >= 0 && contact.bindingIndex < (NSInteger)_bindings.count) {
            [ids addObject:_bindings[(NSUInteger)contact.bindingIndex].identifier];
        }
    }
    for (NSNumber *index in _latched) {
        NSInteger i = index.integerValue;
        if (i >= 0 && i < (NSInteger)_bindings.count) [ids addObject:_bindings[(NSUInteger)i].identifier];
    }
    if (_moveBindingIndex) {
        NSInteger i = _moveBindingIndex.integerValue;
        if (i >= 0 && i < (NSInteger)_bindings.count) [ids addObject:_bindings[(NSUInteger)i].identifier];
    }
    return ids;
}

// ---------------------------------------------------------------------------
// Layout interpretation
// ---------------------------------------------------------------------------

- (nullable NCLRKeyMouseBinding *)bindingForRecord:(NSDictionary<NSString *, id> *)record
                                            index:(NSInteger)index {
    id identifierValue = record[@"id"];
    if (![identifierValue isKindOfClass:NSString.class] || [identifierValue length] == 0) return nil;
    NSString *identifier = identifierValue;
    NSValue *frameValue = record[@"frame"];
    if (![frameValue isKindOfClass:NSValue.class]) return nil;
    CGRect frame = NCLR_NSVALUE_CGRECT(frameValue);
    NCLRKeyMouseBinding *binding = [NCLRKeyMouseBinding new];
    binding.identifier = identifier;
    binding.index = index;
    binding.frame = frame;
    binding.mouseButton = -1;
    binding.trigger = @"tap";
    binding.swipe = [record[@"swipe"] boolValue];
    id repeat = record[@"repeatRate"];
    if ([repeat isKindOfClass:NSNumber.class] || [repeat isKindOfClass:NSString.class]) {
        double rate = [repeat doubleValue];
        if (!isfinite(rate)) rate = 10.0;
        rate = fmin(15.0, fmax(1.0, round(rate)));
        binding.repeatInterval = 1.0 / rate;
    } else {
        binding.repeatInterval = 0.1;
    }

    if ([identifier isEqualToString:@"move"]) {
        binding.trigger = @"tap";
        return binding;
    }

    NSMutableArray<NSNumber *> *usages = [NSMutableArray array];
    NSInteger mouseButton = -1;
    BOOL keyboard = NO;
    id keysValue = record[@"keys"];
    id keyValue = record[@"key"];
    NSArray *names = nil;
    if ([keysValue isKindOfClass:NSArray.class] && [(NSArray *)keysValue count] > 0) {
        names = keysValue;
    } else if ([keyValue isKindOfClass:NSString.class] && [(NSString *)keyValue length] > 0) {
        names = @[keyValue];
    }
    for (id value in names ?: @[]) {
        if (![value isKindOfClass:NSString.class]) continue;
        if (NCLRIsKeyboardName(value)) { keyboard = YES; continue; }
        NSInteger mouse = NCLRMouseButtonForKeyName(value);
        if (mouse >= 0) { if (mouseButton < 0) mouseButton = mouse; continue; }
        uint16_t usage = [NCLRKeyMouseSynth usageForKeyName:value];
        if (usage != 0) [usages addObject:@(usage)];
    }
    // Built-in rows are recognisable even when the saved record only carries
    // geometry (the launcher omits the obvious default binding).
    if (!keyboard && mouseButton < 0 && usages.count == 0) {
        NSDictionary<NSString *, id> *fallback = @{
            @"jump": @(NCLRHIDSpace), @"sneak": @(NCLRHIDLeftShift),
            @"sprint": @(NCLRHIDLeftControl), @"pause": @(NCLRHIDEscape),
            @"chat": @(0x17), @"settings": @(0x3A), @"debug": @(0x3C),
            @"perspective": @(0x3E), @"inventory": @(0x08), @"offhand": @(0x09),
            @"escape": @(NCLRHIDEscape),
        };
        NSNumber *usage = fallback[identifier];
        if (usage) [usages addObject:usage];
        else if ([identifier isEqualToString:@"attack"]) mouseButton = 0;
        else if ([identifier isEqualToString:@"use"] || [identifier isEqualToString:@"shield"]) mouseButton = 1;
        else if ([identifier isEqualToString:@"keyboard"]) keyboard = YES;
    }
    binding.usages = usages;
    binding.mouseButton = mouseButton;
    binding.keyboard = keyboard;
    id trigger = record[@"trigger"];
    if ([trigger isKindOfClass:NSString.class]) {
        NSString *t = [(NSString *)trigger lowercaseString];
        if ([t isEqualToString:@"tap"] || [t isEqualToString:@"hold"] || [t isEqualToString:@"repeat"]) {
            binding.trigger = t;
        }
    } else if ([identifier isEqualToString:@"sprint"] ||
               ([identifier isEqualToString:@"sneak"] && ![_movement isEqualToString:@"joystick"])) {
        binding.trigger = @"hold";
    }
    return binding;
}

- (void)loadBindings {
    [_bindings removeAllObjects];
    NSInteger index = 0;
    for (NSDictionary<NSString *, id> *record in _controls) {
        NCLRKeyMouseBinding *binding = [self bindingForRecord:record index:index];
        if (binding) {
            [_bindings addObject:binding];
        }
        index += 1;
    }
}

- (NSArray<NCLRKeyMouseEvent *> *)replaceControls:(NSArray<NSDictionary<NSString *, id> *> *)controls
                                          movement:(NSString *)movement
                                       interaction:(NSString *)interaction
                                          viewport:(CGSize)viewport {
    NSArray<NCLRKeyMouseEvent *> *released = [self reset];
    _controls = [controls copy] ?: @[];
    _viewport = viewport;
    _movement = [movement copy] ?: @"dpad";
    _interaction = [interaction copy] ?: @"crosshair";
    [self loadBindings];
    return released;
}

// ---------------------------------------------------------------------------
// Low-level key/button ownership. `tap` and `hold` share these counts, so a
// second finger can never release a key the first is still holding.
// ---------------------------------------------------------------------------

- (NSMutableArray<NCLRKeyMouseEvent *> *)newEvents {
    return [NSMutableArray array];
}

- (void)pressKeyUsage:(uint16_t)usage into:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    NSNumber *key = @(usage);
    NSInteger count = [_keyCounts[key] integerValue];
    _keyCounts[key] = @(count + 1);
    if (count == 0) [events addObject:[NCLRKeyMouseEvent keyWithUsage:usage down:YES repeat:NO]];
}

- (void)releaseKeyUsage:(uint16_t)usage into:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    NSNumber *key = @(usage);
    NSInteger count = [_keyCounts[key] integerValue];
    if (count <= 0) return;
    if (count == 1) {
        [_keyCounts removeObjectForKey:key];
        [events addObject:[NCLRKeyMouseEvent keyWithUsage:usage down:NO repeat:NO]];
    } else {
        _keyCounts[key] = @(count - 1);
    }
}

- (void)pressMouseButton:(NSInteger)button into:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    NSNumber *key = @(button);
    NSInteger count = [_mouseCounts[key] integerValue];
    _mouseCounts[key] = @(count + 1);
    if (count == 0) [events addObject:[NCLRKeyMouseEvent mouseButton:button down:YES]];
}

- (void)releaseMouseButton:(NSInteger)button into:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    NSNumber *key = @(button);
    NSInteger count = [_mouseCounts[key] integerValue];
    if (count <= 0) return;
    if (count == 1) {
        [_mouseCounts removeObjectForKey:key];
        [events addObject:[NCLRKeyMouseEvent mouseButton:button down:NO]];
    } else {
        _mouseCounts[key] = @(count - 1);
    }
}

- (void)pressBinding:(NCLRKeyMouseBinding *)binding into:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    if (binding.keyboard) return; // the host opens the text view instead of holding a key
    for (NSNumber *usage in binding.usages) [self pressKeyUsage:usage.unsignedShortValue into:events];
    if (binding.mouseButton >= 0) [self pressMouseButton:binding.mouseButton into:events];
}

- (void)releaseBinding:(NCLRKeyMouseBinding *)binding into:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    if (binding.keyboard) return;
    if (binding.mouseButton >= 0) [self releaseMouseButton:binding.mouseButton into:events];
    for (NSNumber *usage in binding.usages.reverseObjectEnumerator) {
        [self releaseKeyUsage:usage.unsignedShortValue into:events];
    }
}

- (void)emitRepeatForBinding:(NCLRKeyMouseBinding *)binding into:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    if (binding.keyboard) return;
    for (NSNumber *usage in binding.usages) {
        uint16_t u = usage.unsignedShortValue;
        if ([_keyCounts[@(u)] integerValue] > 0) {
            [events addObject:[NCLRKeyMouseEvent keyWithUsage:u down:YES repeat:YES]];
        }
    }
}

// ---------------------------------------------------------------------------
// Movement
// ---------------------------------------------------------------------------

- (NCLRKeyMouseBinding *)moveBinding {
    for (NCLRKeyMouseBinding *binding in _bindings) {
        if ([binding.identifier isEqualToString:@"move"]) return binding;
    }
    return nil;
}

- (NSArray<NSNumber *> *)movementUsagesForPoint:(CGPoint)point {
    NCLRKeyMouseBinding *binding = [self moveBinding];
    if (!binding || binding.frame.size.width <= 0 || binding.frame.size.height <= 0) return @[];
    CGRect frame = binding.frame;
    CGPoint center = CGPointMake(CGRectGetMidX(frame), CGRectGetMidY(frame));
    CGFloat halfW = frame.size.width / 2.0;
    CGFloat halfH = frame.size.height / 2.0;
    CGFloat dx = (point.x - center.x) / halfW;
    CGFloat dy = (point.y - center.y) / halfH;
    BOOL joystick = [_movement isEqualToString:@"joystick"];
    CGFloat dead = 0.35;
    if (!joystick) {
        // A D-pad reads its four directional thirds. The middle cell (sneak)
        // is a separate, smaller row in the layout and wins hit-testing.
        dead = 0.22;
    }
    if (hypot(dx, dy) < dead) return @[];
    NSMutableArray<NSNumber *> *usages = [NSMutableArray array];
    // Directly forward/back or left/right. Diagonal thresholds are slightly
    // lower so the thumb can hold two directions without hitting a corner.
    CGFloat axis = dead * 0.80;
    if (dy <= -axis) [usages addObject:@(0x1A)]; // W
    if (dy >= axis) [usages addObject:@(0x16)];  // S
    if (dx <= -axis) [usages addObject:@(0x04)]; // A
    if (dx >= axis) [usages addObject:@(0x07)];  // D
    return usages;
}

- (void)updateJoystickWithPoint:(CGPoint)point into:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    _movePoint = point;
    NSSet<NSNumber *> *wanted = [NSSet setWithArray:[self movementUsagesForPoint:point]];
    NSNumber *forward = @(0x1A);
    BOOL forwardNew = [wanted containsObject:forward] && ![_joystickUsages containsObject:forward];
    // Deterministic order: W, S, A, D was the order above, but set iteration
    // is not. Emit in a fixed HID order, releases first.
    NSArray<NSNumber *> *order = @[@(0x04), @(0x16), @(0x1A), @(0x07)];
    for (NSNumber *usage in order) {
        if ([_joystickUsages containsObject:usage] && ![wanted containsObject:usage]) {
            [_joystickUsages removeObject:usage];
            [self releaseKeyUsage:usage.unsignedShortValue into:events];
        }
    }
    for (NSNumber *usage in order) {
        if ([wanted containsObject:usage] && ![_joystickUsages containsObject:usage]) {
            [_joystickUsages addObject:usage];
            [self pressKeyUsage:usage.unsignedShortValue into:events];
        }
    }
    // RML's forwardLock: a second forward tap within 0.26 s latches sprint
    // (Left Control) for as long as the forward direction is held.
    if (forwardNew && _doubleTapSprintEnabled) {
        if (_hasForwardTap && _lastNow - _lastForwardTapTime <= 0.26) {
            _sprintLatched = YES;
            _hasForwardTap = NO;
            [self pressKeyUsage:0xE0 into:events];
        } else {
            _hasForwardTap = YES;
            _lastForwardTapTime = _lastNow;
        }
    }
    if (![wanted containsObject:forward] && _sprintLatched) {
        _sprintLatched = NO;
        [self releaseKeyUsage:0xE0 into:events];
    }
}

- (void)releaseJoystickInto:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    NSArray<NSNumber *> *order = @[@(0x04), @(0x16), @(0x1A), @(0x07)];
    for (NSNumber *usage in order) {
        if ([_joystickUsages containsObject:usage]) {
            [_joystickUsages removeObject:usage];
            [self releaseKeyUsage:usage.unsignedShortValue into:events];
        }
    }
    if (_sprintLatched) {
        _sprintLatched = NO;
        [self releaseKeyUsage:0xE0 into:events];
    }
    _movePoint = CGPointMake(NAN, NAN);
}

// ---------------------------------------------------------------------------
// Hit testing and touch lifecycle
// ---------------------------------------------------------------------------

- (NSInteger)hitBindingAtPoint:(CGPoint)point {
    // Later rows draw above earlier ones (sneak's centre cell above move, the
    // top strip above the board); iterate backwards like the engine does.
    for (NSInteger i = (NSInteger)_bindings.count - 1; i >= 0; i -= 1) {
        if (CGRectContainsPoint(_bindings[(NSUInteger)i].frame, point)) return i;
    }
    return -1;
}

- (void)removeContact:(NCLRKeyMouseContact *)contact events:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    if (contact.holdingRight) [self releaseMouseButton:1 into:events];
    if (contact.role == NCLRKeyMouseRoleControl && contact.bindingIndex >= 0 &&
        contact.bindingIndex < (NSInteger)_bindings.count) {
        NCLRKeyMouseBinding *binding = _bindings[(NSUInteger)contact.bindingIndex];
        if (![binding.trigger isEqualToString:@"hold"]) {
            [self releaseBinding:binding into:events];
        }
    } else if (contact.role == NCLRKeyMouseRoleMove) {
        [self releaseJoystickInto:events];
        _moveTouch = nil;
        _moveBindingIndex = nil;
    } else if (contact.role == NCLRKeyMouseRoleDirect) {
        if (contact.directActive) {
            [self releaseMouseButton:0 into:events];
            contact.directActive = NO;
        }
        if (_directTouch && _directTouch.unsignedIntegerValue == contact.identifier) _directTouch = nil;
    } else if (contact.role == NCLRKeyMouseRoleLook) {
        if (contact.holding) {
            [self releaseMouseButton:0 into:events];
            contact.holding = NO;
        }
    }
    [_contacts removeObjectForKey:@(contact.identifier)];
}

- (void)cancelControlContact:(NCLRKeyMouseContact *)contact events:(NSMutableArray<NCLRKeyMouseEvent *> *)events {
    if (contact.role != NCLRKeyMouseRoleControl || contact.bindingIndex < 0 ||
        contact.bindingIndex >= (NSInteger)_bindings.count) return;
    NCLRKeyMouseBinding *binding = _bindings[(NSUInteger)contact.bindingIndex];
    if ([binding.trigger isEqualToString:@"hold"]) {
        if (contact.latchedHere) {
            NSNumber *key = @(contact.bindingIndex);
            NCLRKeyMouseBinding *latched = _latched[key];
            if (latched) {
                [_latched removeObjectForKey:key];
                [self releaseBinding:latched into:events];
            }
            contact.latchedHere = NO;
        }
    }
}

- (NSArray<NCLRKeyMouseEvent *> *)touch:(NSUInteger)identifier
                                  phase:(NCLRKeyMouseTouchPhase)phase
                                  point:(CGPoint)point
                                   time:(NSTimeInterval)time {
    NSMutableArray<NCLRKeyMouseEvent *> *events = [self newEvents];
    NSNumber *key = @(identifier);
    _lastNow = time;
    NCLRKeyMouseContact *existing = _contacts[key];

    if (phase == NCLRKeyMouseTouchBegan) {
        if (existing) [self removeContact:existing events:events];
        if (point.x != point.x || point.y != point.y) { // NaN guard
            return events;
        }
        NSInteger hit = [self hitBindingAtPoint:point];
        NCLRKeyMouseContact *contact = [NCLRKeyMouseContact new];
        contact.identifier = identifier;
        contact.start = point;
        contact.last = point;
        contact.current = point;
        contact.startTime = time;
        contact.bindingIndex = -1;
        if (hit >= 0) {
            NCLRKeyMouseBinding *binding = _bindings[(NSUInteger)hit];
            contact.bindingIndex = hit;
            if ([binding.identifier isEqualToString:@"move"]) {
                contact.role = NCLRKeyMouseRoleMove;
                if (_moveTouch) {
                    // A second finger on the joystick is consumed but does
                    // not steal the first finger's direction.
                    contact.role = NCLRKeyMouseRoleControl;
                    contact.bindingIndex = -1;
                } else {
                    _moveTouch = key;
                    _moveBindingIndex = @(hit);
                    [self updateJoystickWithPoint:point into:events];
                }
            } else {
                contact.role = NCLRKeyMouseRoleControl;
                BOOL alreadyTouching = NO;
                for (NCLRKeyMouseContact *other in _contacts.allValues) {
                    if (other.role == NCLRKeyMouseRoleControl && other.bindingIndex == hit) { alreadyTouching = YES; break; }
                }
                if (binding.keyboard) {
                    if (!alreadyTouching) [events addObject:[NCLRKeyMouseEvent keyboardEvent]];
                    contact.keyboardSent = YES;
                } else if ([binding.trigger isEqualToString:@"hold"]) {
                    if (!alreadyTouching) {
                        NCLRKeyMouseBinding *latched = _latched[@(hit)];
                        if (latched) {
                            [_latched removeObjectForKey:@(hit)];
                            [self releaseBinding:latched into:events];
                        } else {
                            [self pressBinding:binding into:events];
                            _latched[@(hit)] = binding;
                            contact.latchedHere = YES;
                        }
                    }
                } else if ([binding.trigger isEqualToString:@"repeat"]) {
                    [self pressBinding:binding into:events];
                    contact.nextRepeat = time + 0.35;
                } else {
                    [self pressBinding:binding into:events];
                }
            }
        } else if ([_interaction isEqualToString:@"touch"]) {
            // Direct-touch interaction: the finger is a mouse pointer. The
            // pointer is moved before the press, exactly like RML's VM-off mode.
            contact.role = NCLRKeyMouseRoleDirect;
            if (_directTouch == nil) {
                _directTouch = key;
                contact.directActive = YES;
                [events addObject:[NCLRKeyMouseEvent mouseMoveToPoint:point]];
                [self pressMouseButton:0 into:events];
            }
        } else {
            // Look/empty area: the second finger right-clicks (RML's grab
            // mode) and a pair of fingers pinches to scroll instead of
            // turning the camera. A third finger is swallowed.
            NSUInteger lookCount = 0;
            NCLRKeyMouseContact *firstLook = nil;
            for (NCLRKeyMouseContact *other in _contacts.allValues) {
                if (other.role == NCLRKeyMouseRoleLook) {
                    lookCount += 1;
                    if (!firstLook) firstLook = other;
                }
            }
            if (lookCount >= 2) {
                contact.role = NCLRKeyMouseRoleControl;
                contact.bindingIndex = -1;
            } else {
                contact.role = NCLRKeyMouseRoleLook;
                if (lookCount == 1 && firstLook && ![_interaction isEqualToString:@"touch"]) {
                    [self pressMouseButton:1 into:events];
                    contact.holdingRight = YES;
                    // A two-finger tap right-clicks: neither finger also
                    // left-clicks on lift.
                    firstLook.moved = YES;
                    _pinchActive = YES;
                    _pinchDistance = hypot(firstLook.current.x - point.x,
                                           firstLook.current.y - point.y);
                }
            }
        }
        _contacts[key] = contact;
        return events;
    }

    if (!existing) return events;
    if (phase == NCLRKeyMouseTouchMoved) {
        CGPoint delta = CGPointMake(point.x - existing.last.x, point.y - existing.last.y);
        existing.last = point;
        existing.current = point;
        if (existing.role == NCLRKeyMouseRoleControl) {
            NCLRKeyMouseBinding *binding = existing.bindingIndex >= 0 &&
                existing.bindingIndex < (NSInteger)_bindings.count
                ? _bindings[(NSUInteger)existing.bindingIndex] : nil;
            if (binding.swipe && (delta.x != 0.0 || delta.y != 0.0)) {
                [events addObject:[NCLRKeyMouseEvent lookDX:delta.x dy:delta.y]];
            }
        } else if (existing.role == NCLRKeyMouseRoleMove) {
            [self updateJoystickWithPoint:point into:events];
        } else if (existing.role == NCLRKeyMouseRoleDirect) {
            if (existing.directActive) [events addObject:[NCLRKeyMouseEvent mouseMoveToPoint:point]];
        } else if (existing.role == NCLRKeyMouseRoleLook) {
            NSUInteger lookCount = 0;
            NCLRKeyMouseContact *otherLook = nil;
            for (NCLRKeyMouseContact *other in _contacts.allValues) {
                if (other.role == NCLRKeyMouseRoleLook && other != existing) {
                    lookCount += 1;
                    otherLook = other;
                }
            }
            if (lookCount == 1 && _pinchActive && otherLook) {
                // Two fingers zoom (scroll) instead of turning the view.
                CGFloat distance = hypot(point.x - otherLook.current.x,
                                         point.y - otherLook.current.y);
                CGFloat lines = (distance - _pinchDistance) / 12.0;
                _pinchDistance = distance;
                existing.moved = YES;
                if (lines != 0.0) {
                    [events addObject:[NCLRKeyMouseEvent scrollDX:0 dy:lines]];
                }
            } else {
                if (!existing.moved &&
                    hypot(point.x - existing.start.x, point.y - existing.start.y) >= 6.0) {
                    existing.moved = YES;
                }
                if (delta.x != 0.0 || delta.y != 0.0) {
                    [events addObject:[NCLRKeyMouseEvent lookDX:delta.x dy:delta.y]];
                }
            }
        }
        return events;
    }

    if (phase == NCLRKeyMouseTouchCancelled) {
        if (existing.role == NCLRKeyMouseRoleControl) {
            [self cancelControlContact:existing events:events];
        }
        if (existing.holdingRight) [self releaseMouseButton:1 into:events];
        [self removeContact:existing events:events];
        [self syncPinchState];
        return events;
    }

    // Ended
    if (existing.role == NCLRKeyMouseRoleControl && existing.bindingIndex >= 0 &&
        existing.bindingIndex < (NSInteger)_bindings.count) {
        NCLRKeyMouseBinding *binding = _bindings[(NSUInteger)existing.bindingIndex];
        if ([binding.trigger isEqualToString:@"hold"]) {
            if (existing.latchedHere) {
                // A normal lift keeps the latch. A second tap toggles it off.
            }
        } else {
            [self releaseBinding:binding into:events];
        }
    } else if (existing.role == NCLRKeyMouseRoleLook) {
        if (existing.holding) {
            [self releaseMouseButton:0 into:events];
            existing.holding = NO;
        } else if (!existing.moved && !existing.holdingRight
                   && time - existing.startTime < 0.30) {
            [events addObject:[NCLRKeyMouseEvent mouseButton:0 down:YES]];
            [events addObject:[NCLRKeyMouseEvent mouseButton:0 down:NO]];
        }
    }
    if (existing.holdingRight) [self releaseMouseButton:1 into:events];
    [self removeContact:existing events:events];
    [self syncPinchState];
    return events;
}

/// Keeps the pinch distance tied to the two look fingers; one finger left
/// means the remaining finger turns the view again.
- (void)syncPinchState {
    NSUInteger lookCount = 0;
    CGPoint a = CGPointZero, b = CGPointZero;
    for (NCLRKeyMouseContact *contact in _contacts.allValues) {
        if (contact.role == NCLRKeyMouseRoleLook) {
            lookCount += 1;
            if (lookCount == 1) a = contact.current;
            else if (lookCount == 2) b = contact.current;
        }
    }
    if (lookCount == 2) {
        _pinchActive = YES;
        _pinchDistance = hypot(a.x - b.x, a.y - b.y);
    } else {
        _pinchActive = NO;
        _pinchDistance = 0;
    }
}

- (NSArray<NCLRKeyMouseEvent *> *)tick:(NSTimeInterval)time {
    NSMutableArray<NCLRKeyMouseEvent *> *events = [self newEvents];
    _lastNow = time;
    NSArray<NSNumber *> *ids = [_contacts.allKeys sortedArrayUsingSelector:@selector(compare:)];
    for (NSNumber *key in ids) {
        NCLRKeyMouseContact *contact = _contacts[key];
        if (!contact) continue;
        if (contact.role == NCLRKeyMouseRoleLook &&
            !contact.moved && !contact.holding && time - contact.startTime >= 0.35) {
            // Hold on the world: mine (left down) until the finger lifts.
            contact.holding = YES;
            [self pressMouseButton:0 into:events];
        } else if (contact.role == NCLRKeyMouseRoleControl &&
                   contact.bindingIndex >= 0 &&
                   contact.bindingIndex < (NSInteger)_bindings.count) {
            NCLRKeyMouseBinding *binding = _bindings[(NSUInteger)contact.bindingIndex];
            if ([binding.trigger isEqualToString:@"repeat"] && time >= contact.nextRepeat) {
                contact.nextRepeat = time + binding.repeatInterval;
                [self emitRepeatForBinding:binding into:events];
            }
        }
    }
    return events;
}

- (NSArray<NCLRKeyMouseEvent *> *)cancelTouch:(NSUInteger)identifier {
    NSNumber *key = @(identifier);
    NCLRKeyMouseContact *contact = _contacts[key];
    if (!contact) return @[];
    NSMutableArray<NCLRKeyMouseEvent *> *events = [self newEvents];
    [self removeContact:contact events:events];
    return events;
}

- (NSArray<NCLRKeyMouseEvent *> *)reset {
    NSMutableArray<NCLRKeyMouseEvent *> *events = [self newEvents];
    NSArray<NSNumber *> *ids = [_contacts.allKeys sortedArrayUsingSelector:@selector(compare:)];
    for (NSNumber *key in ids) {
        NCLRKeyMouseContact *contact = _contacts[key];
        if (!contact) continue;
        if (contact.bindingIndex >= 0 && contact.bindingIndex < (NSInteger)_bindings.count) {
            if (contact.latchedHere) {
                NSNumber *index = @(contact.bindingIndex);
                NCLRKeyMouseBinding *binding = _latched[index];
                if (binding) {
                    [_latched removeObjectForKey:index];
                    [self releaseBinding:binding into:events];
                    contact.latchedHere = NO;
                }
            }
        }
        [self removeContact:contact events:events];
    }
    // Release anything a latched hold left behind even without a finger.
    NSArray<NSNumber *> *latchedKeys = [_latched.allKeys sortedArrayUsingSelector:@selector(compare:)];
    for (NSNumber *key in latchedKeys) {
        NCLRKeyMouseBinding *binding = _latched[key];
        [_latched removeObjectForKey:key];
        if (binding) [self releaseBinding:binding into:events];
    }
    [self releaseJoystickInto:events];
    _moveTouch = nil;
    _moveBindingIndex = nil;
    _directTouch = nil;
    // Defensive final sweep in a deterministic order: anything still counted
    // after contacts are gone is a synth bug, but the player must not be stuck.
    NSArray<NSNumber *> *keys = [_keyCounts.allKeys sortedArrayUsingSelector:@selector(compare:)];
    for (NSNumber *usage in keys) {
        NSInteger count = [_keyCounts[usage] integerValue];
        for (NSInteger i = 0; i < count; i += 1) {
            [self releaseKeyUsage:usage.unsignedShortValue into:events];
        }
    }
    NSArray<NSNumber *> *buttons = [_mouseCounts.allKeys sortedArrayUsingSelector:@selector(compare:)];
    for (NSNumber *button in buttons) {
        NSInteger count = [_mouseCounts[button] integerValue];
        for (NSInteger i = 0; i < count; i += 1) {
            [self releaseMouseButton:button.integerValue into:events];
        }
    }
    [_contacts removeAllObjects];
    [_latched removeAllObjects];
    _pinchActive = NO;
    _pinchDistance = 0;
    [_joystickUsages removeAllObjects];
    _movePoint = CGPointMake(NAN, NAN);
    return events;
}

@end

NS_ASSUME_NONNULL_END
