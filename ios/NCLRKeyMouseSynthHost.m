#import "NCLRKeyMouseSynthHost.h"
#import "NCLRKeyMouseSynthView.h"
#import "NCLRTouchpad.h"
#import "NCLRControlLayout.h"
#import <UIKit/UIKit.h>
#import <GameController/GameController.h>
#import <QuartzCore/QuartzCore.h>
#import <math.h>

extern void horizon_ios_synthetic_key(uint16_t usage, int pressed, int repeat);
extern void horizon_ios_synthetic_mouse_button(int button, int pressed);
extern void horizon_ios_hardware_mouse_position(double x, double y);
extern void horizon_ios_hardware_mouse_button(int button, int pressed);
extern void horizon_ios_hardware_mouse_scroll(double dx, double dy);
extern void horizon_ios_add_motion(double dx, double dy);
extern int horizon_ios_menu_open(void);
extern void horizon_ios_register_menu_open_callback(void (*callback)(int));
/// Tells the engine that the shell's native menu pointer owns the menu's raw
/// touches now, so the engine stops drawing its own L/R pair (the native
/// view draws one). The engine keeps its routing as a fallback for builds
/// where the overlay never appears.
extern void horizon_ios_set_native_menu_pointer(int enabled);
/// The world controls the game drew this frame, as JSON rows with
/// screen-fraction rects and the keys each row presses. The caller owns the
/// string and must free it; NULL when the game showed no touch HUD.
extern char *horizon_ios_touch_controls_json(void);
extern char *horizon_ios_menu_controls_json(void);
extern void horizon_ios_set_touch_snapshot_enabled(int enabled);
extern void horizon_ios_touch_claim(uint64_t identifier, int phase, float x, float y);
extern int horizon_ios_touch_claim_result(uint64_t identifier);
extern void horizon_ios_touch_claim_clear(uint64_t identifier);

/// The launcher's keymap, shared with the keypad editor: where the menu
/// pointer's L and R sit and how large they are (`menuButtons` in
/// keymap.json). The implementation lives in main_l1.m.
@interface NCLRKeymap : NSObject
+ (instancetype)shared;
- (CGPoint)menuButtonCentre:(NSInteger)index controller:(NSString *)controller;
- (CGFloat)menuButtonScaleForController:(NSString *)controller;
@end

@interface NCLRKeyMouseSynthWindow : UIWindow
@end

@implementation NCLRKeyMouseSynthWindow
- (BOOL)canBecomeKeyWindow { return NO; }
@end

@interface NCLRKeyMouseSynthHost () <NCLRKeyMouseSynthViewDelegate> {
    NSTimer *_timer;
    NSTimeInterval _firstWindowSeen;
    BOOL _sawMenu;
    BOOL _suspended;
    BOOL _imeVisible;
    BOOL _running;
    BOOL _menuMode;
    BOOL _menuOpen;
    BOOL _claimMode;
    NSString *_profileStamp;
    NSString *_snapshotStamp;
    NSString *_menuStamp;
    NSString *_importedStamp;
    NCLRControlLayout *_importedLayout;
    CGSize _layoutSize;
}
@property (nonatomic, strong, nullable) NCLRKeyMouseSynthWindow *overlayWindow;
@property (nonatomic, strong, nullable) NCLRKeyMouseSynthView *synthView;
@property (nonatomic, strong, nullable) NCLRTouchpadProfile *profile;
@property (nonatomic, strong, nullable) NCLRControlLayout *importedLayout;
@property (nonatomic, assign) BOOL debugHUD;
@end

static NSString *NCLRSynthDocuments(void) {
    return NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES).firstObject
        ?: NSTemporaryDirectory();
}

static BOOL NCLRSynthFlagFile(NSString *name) {
    return [NSFileManager.defaultManager fileExistsAtPath:
            [NCLRSynthDocuments() stringByAppendingPathComponent:name]];
}

static BOOL NCLRSynthDebugHUD(void) {
    NSString *value = NSProcessInfo.processInfo.environment[@"NCLR_NATIVE_SYNTH_DEBUG"];
    if ([value isEqualToString:@"1"] || [value isEqualToString:@"true"]) return YES;
    return NCLRSynthFlagFile(@"native-synth-debug.txt");
}

/// TouchController is its own engine-side control system with a `touch_input`
/// claim hook. The native overlay would consume fingers before that hook, so
/// step aside whenever an enabled TouchController mod is installed. A mod
/// explicitly disabled in horizon-mods.txt / NCLRModsEnabled does not count.
static BOOL NCLRSynthTouchControllerEnabled(void) {
    NSString *mods = [NCLRSynthDocuments() stringByAppendingPathComponent:@"horizon-mods"];
    NSArray<NSString *> *files = [NSFileManager.defaultManager contentsOfDirectoryAtPath:mods error:nil];
    NSDictionary<NSString *, NSNumber *> *stored =
        [NSUserDefaults.standardUserDefaults dictionaryForKey:@"NCLRModsEnabled"];
    NSString *switches = [NSString stringWithContentsOfFile:
        [NCLRSynthDocuments() stringByAppendingPathComponent:@"horizon-mods.txt"]
        encoding:NSUTF8StringEncoding error:nil];
    for (NSString *file in files) {
        NSString *lower = file.lowercaseString;
        if (![file.pathExtension.lowercaseString isEqualToString:@"hmod"] ||
            !([lower containsString:@"touch_controller"] || [lower containsString:@"touch-controller"] ||
              [lower containsString:@"touchcontroller"])) continue;
        NSNumber *pref = stored[file];
        if (pref && !pref.boolValue) continue;
        if (switches) {
            BOOL explicitlyDisabled = NO;
            for (NSString *line in [switches componentsSeparatedByString:@"\n"]) {
                if (![line hasPrefix:@"mod."] || ![line.lowercaseString containsString:@"touch"]) continue;
                if ([line hasSuffix:@":false"]) explicitlyDisabled = YES;
                if ([line hasSuffix:@":true"]) explicitlyDisabled = NO;
            }
            if (explicitlyDisabled) continue;
        }
        return YES;
    }
    return NO;
}

BOOL NCLRKeyMouseSynthEnabled(void) {
    static BOOL enabled;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        NSString *value = NSProcessInfo.processInfo.environment[@"NCLR_NATIVE_KEYMOUSE_SYNTH"];
        BOOL forcedOff = [value isEqualToString:@"0"] || [value isEqualToString:@"false"];
        // A TouchController mod is no longer a reason to disable the relay:
        // its `touch_input` hook sees every finger first and claims the ones
        // on its own controls (see claimMode below).
        enabled = !forcedOff && !NCLRSynthFlagFile(@"disable-native-synth.txt");
    });
    return enabled;
}

static UIWindow *NCLRSynthWinitWindow(void) {
    UIWindow *fallback = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (window.hidden || window.alpha < 0.01 || window.windowLevel > UIWindowLevelNormal + 0.5) continue;
            if (![NSStringFromClass(window.class) containsString:@"Winit"]) continue;
            if (window.isKeyWindow) return window;
            if (!fallback) fallback = window;
        }
    }
    return fallback;
}

static NSString *NCLRSynthProfileStamp(NCLRTouchpadProfile *profile) {
    NSString *path = [NCLRSynthDocuments() stringByAppendingPathComponent:@"touchpad.json"];
    NSDictionary<NSFileAttributeKey, id> *attrs = [NSFileManager.defaultManager attributesOfItemAtPath:path error:nil];
    NSDate *date = attrs[NSFileModificationDate];
    NSNumber *size = attrs[NSFileSize];
    return [NSString stringWithFormat:@"%@|%@|%@|%@|%d", profile.movement, profile.interaction,
            @(date.timeIntervalSince1970), size, NCLRSynthHardwareInputAttached() ? 1 : 0];
}

#pragma mark Menu pointer configuration

/// The controller in use: the touchpad owns its own layout, the launcher
/// keypad and the legacy pixel configuration relay the engine's snapshot.
static BOOL NCLRSynthUsesSnapshot(void) {
    return ![NCLRSynthControllerName() isEqualToString:@"touchpad"];
}

/// The engine enters keyboard/mouse mode when either device is attached.
static BOOL NCLRSynthHardwareInputAttached(void) {
    return GCKeyboard.coalescedKeyboard != nil || GCMouse.mice.count > 0;
}

/// The engine's game directory: where keymap.json, touch-controller.txt and
/// the menu pointer's saved place live (HORIZON_HOME, set at launch).
static NSString *NCLRSynthInstanceHome(void) {
    const char *home = getenv("HORIZON_HOME");
    if (home && *home) return [NSString stringWithUTF8String:home];
    return NCLRSynthDocuments();
}

/// The controller in use, so the pair uses that controller's own places. The
/// selector file is written when the player picks a controller; touchpad is
/// the default (and the only one this synth runs under).
static NSString *NCLRSynthControllerName(void) {
    NSString *selected = [NSString stringWithContentsOfFile:
        [NCLRSynthInstanceHome() stringByAppendingPathComponent:@"touch-controller.txt"]
        encoding:NSUTF8StringEncoding error:nil];
    selected = [selected stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    return [selected isEqualToString:@"keypad"] ? @"keypad" : @"touchpad";
}

/// The pointer drag multiplier the in-game panel set (`virtualMouseSpeed` in
/// keymap.json, falling back to `mouseSensitivity`), clamped like the engine.
static CGFloat NCLRSynthVirtualSpeed(void) {
    NSData *data = [NSData dataWithContentsOfFile:
        [NCLRSynthInstanceHome() stringByAppendingPathComponent:@"keymap.json"]];
    NSDictionary *json = data
        ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    NSNumber *speed = json[@"virtualMouseSpeed"];
    if (![speed isKindOfClass:NSNumber.class] || !isfinite(speed.doubleValue)) {
        speed = json[@"mouseSensitivity"];
    }
    if (![speed isKindOfClass:NSNumber.class] || !isfinite(speed.doubleValue)) return 1.0;
    return MAX(0.5, MIN(10.0, speed.doubleValue));
}

/// Where an older engine build left the pair: `{"x":..,"y":..}` fractions of
/// the screen in `ios-menu-pointer.json`, beside the game's other files. The
/// native pointer honours the same place; it cannot drag the pair (the
/// engine's grip was removed there), so the file is only ever read.
static NSValue *NCLRSynthMenuOffset(void) {
    NSData *data = [NSData dataWithContentsOfFile:
        [NCLRSynthInstanceHome() stringByAppendingPathComponent:@"ios-menu-pointer.json"]];
    NSDictionary *json = data
        ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    NSNumber *x = json[@"x"], *y = json[@"y"];
    if (![x isKindOfClass:NSNumber.class] || ![y isKindOfClass:NSNumber.class]) return nil;
    return [NSValue valueWithCGPoint:CGPointMake(x.doubleValue, y.doubleValue)];
}

#pragma mark Menu mode

/// The game's menu or title is open: the overlay stays up and its touches
/// drive the menu pointer instead of the world controls. The engine stops
/// drawing its own L/R pair for the duration (the native view draws one) but
/// keeps drawing the cursor, which the synthetic pointer events move.
- (void)enterMenuMode {
    if (_menuMode) return;
    _menuMode = YES;
    NCLRKeyMouseSynthView *view = _synthView;
    if (!view) { _menuMode = NO; return; }
    // The world's held keys must not leak into the menu.
    [_synthView resetSynth];
    NSString *controller = NCLRSynthControllerName();
    NCLRMenuPointerSynth *menu = view.menuSynth;
    menu.viewport = view.bounds.size;
    menu.speed = NCLRSynthVirtualSpeed();
    menu.pairScale = [NCLRKeymap.shared menuButtonScaleForController:controller];
    CGPoint left = [NCLRKeymap.shared menuButtonCentre:0 controller:controller];
    CGPoint right = [NCLRKeymap.shared menuButtonCentre:1 controller:controller];
    menu.leftCentre = [NSValue valueWithCGPoint:left];
    menu.rightCentre = [NSValue valueWithCGPoint:right];
    menu.offset = NCLRSynthMenuOffset();
    view.menuMode = YES;
    horizon_ios_set_native_menu_pointer(1);
    [view setNeedsDisplay];
}

- (void)leaveMenuMode {
    if (!_menuMode) return;
    _menuMode = NO;
    horizon_ios_set_native_menu_pointer(0);
    _synthView.menuMode = NO; // Releases the menu's held buttons.
    _synthView.snapshotPressedIds = nil;
    [_synthView reloadMenuButtons:@[]];
    _menuStamp = nil;
}

/// Engine callback on every menu/title state change: the overlay reacts on
/// the next run-loop turn instead of racing a poll every 80 ms.
static void NCLRSynthMenuOpenChanged(int open) {
    NCLRKeyMouseSynthHost *host = NCLRKeyMouseSynthHost.shared;
    [host setMenuOpen:open != 0];
    dispatch_async(dispatch_get_main_queue(), ^{
        [host refresh];
    });
}

@implementation NCLRKeyMouseSynthHost

+ (instancetype)shared {
    static NCLRKeyMouseSynthHost *host;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ host = [[NCLRKeyMouseSynthHost alloc] init]; });
    return host;
}

- (instancetype)init {
    self = [super init];
    if (self) _debugHUD = NCLRSynthDebugHUD();
    return self;
}

- (BOOL)isRunning { return _running; }

- (void)setMenuOpen:(BOOL)open {
    _menuOpen = open;
}

- (void)addObservers {
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(appResigned:) name:UIApplicationWillResignActiveNotification object:nil];
    [center addObserver:self selector:@selector(appResigned:) name:UIApplicationDidEnterBackgroundNotification object:nil];
    [center addObserver:self selector:@selector(appBecameActive:) name:UIApplicationDidBecomeActiveNotification object:nil];
    [center addObserver:self selector:@selector(keyboardWillShow:) name:UIKeyboardWillShowNotification object:nil];
    [center addObserver:self selector:@selector(keyboardWillHide:) name:UIKeyboardWillHideNotification object:nil];
    [center addObserver:self selector:@selector(touchpadChanged:) name:@"NCLRTouchpadChanged" object:nil];
}

- (void)removeObservers {
    [NSNotificationCenter.defaultCenter removeObserver:self];
}

- (void)start {
    if (_running) { [self refresh]; return; }
    _running = YES;
    _sawMenu = NO;
    _suspended = NO;
    _menuOpen = horizon_ios_menu_open() != 0;
    _claimMode = NCLRSynthTouchControllerEnabled();
    horizon_ios_set_touch_snapshot_enabled(NCLRSynthUsesSnapshot() ? 1 : 0);
    horizon_ios_register_menu_open_callback(&NCLRSynthMenuOpenChanged);
    _imeVisible = NO;
    _firstWindowSeen = 0;
    _profileStamp = nil;
    _layoutSize = CGSizeZero;
    [self addObservers];
    _timer = [NSTimer timerWithTimeInterval:0.08 target:self selector:@selector(timerFired:)
                                 userInfo:nil repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:_timer forMode:NSRunLoopCommonModes];
    [self refresh];
}

- (void)stop {
    if (!_running) return;
    _running = NO;
    horizon_ios_set_touch_snapshot_enabled(0);
    horizon_ios_register_menu_open_callback(NULL);
    [_timer invalidate];
    _timer = nil;
    [self removeObservers];
    [self flushAndHide];
    _overlayWindow.hidden = YES;
    _overlayWindow = nil;
    _synthView = nil;
    _profile = nil;
    _profileStamp = nil;
    _snapshotStamp = nil;
    _menuStamp = nil;
    _importedLayout = nil;
    _importedStamp = nil;
    _layoutSize = CGSizeZero;
}

- (void)timerFired:(NSTimer *)timer {
    (void)timer;
    [self refresh];
}

- (void)appResigned:(NSNotification *)note {
    (void)note;
    _suspended = YES;
    [self flushAndHide];
}

- (void)appBecameActive:(NSNotification *)note {
    (void)note;
    _suspended = NO;
    [self refresh];
}

- (void)keyboardWillShow:(NSNotification *)note {
    (void)note;
    _imeVisible = YES;
    [self flushAndHide];
}

- (void)keyboardWillHide:(NSNotification *)note {
    (void)note;
    _imeVisible = NO;
    [self refresh];
}

- (void)touchpadChanged:(NSNotification *)note {
    (void)note;
    [self refresh];
}

- (void)emitEvent:(NCLRKeyMouseEvent *)event {
    NCLRKeyMouseSynthView *view = _synthView;
    if (!view) return;
    switch (event.type) {
        case NCLRKeyMouseEventKey:
            horizon_ios_synthetic_key(event.usage, event.isDown ? 1 : 0, event.repeat ? 1 : 0);
            break;
        case NCLRKeyMouseEventMouseButton:
            horizon_ios_synthetic_mouse_button((int)event.button, event.isDown ? 1 : 0);
            break;
        case NCLRKeyMouseEventMouseMove: {
            CGFloat scale = view.window.screen.scale > 0 ? view.window.screen.scale : UIScreen.mainScreen.scale;
            if (scale <= 0) scale = 1.0;
            horizon_ios_hardware_mouse_position(event.point.x * scale, event.point.y * scale);
            break;
        }
        case NCLRKeyMouseEventLook: {
            CGFloat maxSide = MAX(view.bounds.size.width, view.bounds.size.height);
            if (maxSide <= 0) break;
            // The engine's finger look is 180° per long-side drag: its
            // camera_delta returns degrees and divides by 0.15 for Entity.turn
            // units. `horizon_ios_add_motion` feeds the same look_turn path.
            CGFloat sensitivity = _profile ? _profile.sensitivity : 1.0;
            CGFloat units = 180.0 / (maxSide * 0.15) * sensitivity;
            horizon_ios_add_motion(event.dx * units, event.dy * units);
            break;
        }
        case NCLRKeyMouseEventScroll:
            horizon_ios_hardware_mouse_scroll(event.dx, event.dy);
            break;
        case NCLRKeyMouseEventKeyboard:
            // The native view cannot reach the engine's keyboard toggle, so
            // the keyboard button enters chat and lets the existing IME path
            // request the text view. The menu-open poll then hides this view.
            horizon_ios_synthetic_key(0x17, 1, 0); // T (key.chat)
            horizon_ios_synthetic_key(0x17, 0, 0);
            break;
    }
}

- (void)synthView:(NCLRKeyMouseSynthView *)view didEmitEvent:(NCLRKeyMouseEvent *)event {
    (void)view;
    [self emitEvent:event];
}

- (void)synthViewDidRequestKeyboard:(NCLRKeyMouseSynthView *)view {
    (void)view;
    NCLRKeyMouseEvent *request = [NCLRKeyMouseEvent keyboardEvent];
    [self emitEvent:request];
}

- (void)flushAndHide {
    [self leaveMenuMode];
    if (_synthView) {
        // resetSynth emits every release through the delegate as it walks the
        // press bookkeeping.
        [_synthView resetSynth];
    }
    _overlayWindow.hidden = YES;
}

/// An optional declarative layout in the instance directory
/// (`control-layout.json`, quartz-native or an imported Pojav/FCL/ZL2/Prisma
/// file) takes precedence over touchpad.json when present.
- (void)loadImportedLayoutForViewport:(CGSize)viewport {
    NSString *path = [NCLRSynthInstanceHome() stringByAppendingPathComponent:@"control-layout.json"];
    NSDictionary<NSFileAttributeKey, id> *attrs = [NSFileManager.defaultManager attributesOfItemAtPath:path error:nil];
    NSString *stamp = attrs
        ? [NSString stringWithFormat:@"%@|%@|%@", attrs[NSFileModificationDate], attrs[NSFileSize],
            NSStringFromCGSize(viewport)]
        : nil;
    if (!stamp) {
        _importedLayout = nil;
        _importedStamp = nil;
        return;
    }
    if ([stamp isEqualToString:_importedStamp] && _importedLayout) return;
    NSData *data = [NSData dataWithContentsOfFile:path];
    NSDictionary *json = data
        ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    _importedLayout = [NCLRControlLayout importAny:json];
    _importedStamp = stamp;
}

- (void)reloadProfileForViewport:(CGSize)viewport force:(BOOL)force {
    [self loadImportedLayoutForViewport:viewport];
    if (_importedLayout) {
        NSArray<NSDictionary<NSString *, id> *> *rows =
            [_importedLayout synthRowsForViewport:viewport activeLayer:@"default"];
        _synthView.snapshotPressedIds = nil;
        _synthView.synth.doubleTapSprintEnabled = NO;
        [_synthView reloadWithControls:rows movement:@"dpad" interaction:@"crosshair"];
        _synthView.debugHUD = _debugHUD;
        return;
    }
    NSError *error = nil;
    NCLRTouchpadProfile *profile = [[NCLRTouchpadProfile alloc]
        initWithDocumentsDirectory:NCLRSynthDocuments()];
    if (![profile prepareForGameWithError:&error]) {
        NCLRKeyMouseSynthView *view = _synthView;
        if (view && view.window) {
            [view resetSynth];
        }
        _profile = nil;
        return;
    }
    NSString *stamp = NCLRSynthProfileStamp(profile);
    BOOL same = _profile && [stamp isEqualToString:_profileStamp] &&
        CGSizeEqualToSize(viewport, _layoutSize);
    if (!force && same) return;
    _profile = profile;
    _profileStamp = stamp;
    _layoutSize = viewport;
    NSArray<NSDictionary<NSString *, id> *> *records =
        NCLRTouchpadRuntimeWorldRecords(profile, viewport);
    // In keyboard/mouse mode the engine draws only the touchpad buttons
    // explicitly opted in with showInKeyboardMouseMode; the relay must not
    // highlight buttons the engine hid.
    if (NCLRSynthHardwareInputAttached()) {
        NSMutableArray<NSDictionary<NSString *, id> *> *shown = [NSMutableArray array];
        for (NSDictionary<NSString *, id> *record in records) {
            if ([record[@"showInKeyboardMouseMode"] boolValue]) [shown addObject:record];
        }
        records = shown;
    }
    _synthView.snapshotPressedIds = nil;
    [_synthView reloadMenuButtons:@[]];
    _menuStamp = nil;
    _synthView.synth.doubleTapSprintEnabled = NO;
    [_synthView reloadWithControls:records movement:profile.movement interaction:profile.interaction];
    _synthView.debugHUD = _debugHUD;
}

/// Offers one finger to the engine's `touch_input` mod hook before the synth
/// acts on it. The hook runs on the next engine tick, so a brand-new finger
/// waits one frame for the mod's decision; claim results for all phases are
/// still forwarded so the mod sees the whole gesture.
- (NCLRKeyMouseClaim)synthView:(NCLRKeyMouseSynthView *)view
                  claimTouch:(NSUInteger)identifier
                       phase:(NCLRKeyMouseTouchPhase)phase
                       point:(CGPoint)point {
    (void)view;
    static const int phases[] = {0, 1, 2, 3};
    CGFloat width = MAX(view.bounds.size.width, 1.0);
    CGFloat height = MAX(view.bounds.size.height, 1.0);
    horizon_ios_touch_claim((uint64_t)identifier, phases[phase],
                            (float)(point.x / width), (float)(point.y / height));
    int result = horizon_ios_touch_claim_result((uint64_t)identifier);
    if (phase == NCLRKeyMouseTouchEnded || phase == NCLRKeyMouseTouchCancelled) {
        horizon_ios_touch_claim_clear((uint64_t)identifier);
    }
    if (result == 1) return NCLRKeyMouseClaimClaimed;
    if (result < 0) return NCLRKeyMouseClaimPending;
    return NCLRKeyMouseClaimFree;
}

/// The interaction mode for the snapshot relay: the engine's bedrock
/// interaction setting (`bedrockInteraction` in keymap.json), crosshair only
/// when the player picked it.
static NSString *NCLRSynthSnapshotInteraction(void) {
    NSData *data = [NSData dataWithContentsOfFile:
        [NCLRSynthInstanceHome() stringByAppendingPathComponent:@"keymap.json"]];
    NSDictionary *json = data
        ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    return [json[@"bedrockInteraction"] isEqualToString:@"crosshair"] ? @"crosshair" : @"touch";
}

/// Turns one engine snapshot row into a control row for the synth core: the
/// core already understands `id` + `frame` + `keys` + `trigger`, maps key
/// names to usages and falls back to the built-in ids. The movement pad
/// exports no keys and keeps the `move` id the core handles as the D-pad.
static NSDictionary<NSString *, id> *NCLRSynthSnapshotControl(NSDictionary<NSString *, id> *row,
                                                              CGSize viewport) {
    NSString *identifier = row[@"id"];
    NSArray<NSNumber *> *rect = row[@"rect"];
    if (![identifier isKindOfClass:NSString.class] || identifier.length == 0) return nil;
    if (![rect isKindOfClass:NSArray.class] || rect.count != 4) return nil;
    for (NSNumber *value in rect) {
        if (![value isKindOfClass:NSNumber.class] || !isfinite(value.doubleValue)) return nil;
    }
    if ([identifier hasPrefix:@"control."]) identifier = [identifier substringFromIndex:8];
    CGRect frame = CGRectMake([rect[0] doubleValue] * viewport.width,
                              [rect[1] doubleValue] * viewport.height,
                              [rect[2] doubleValue] * viewport.width,
                              [rect[3] doubleValue] * viewport.height);
    if (CGRectIsEmpty(frame)) return nil;
    NSMutableDictionary<NSString *, id> *control = [NSMutableDictionary dictionary];
    control[@"id"] = identifier;
    control[@"frame"] = [NSValue valueWithCGRect:frame];
    NSArray<NSString *> *keys = row[@"keys"];
    if ([keys isKindOfClass:NSArray.class] && keys.count > 0) control[@"keys"] = keys;
    // An extra button the engine latches on: a tap here holds until the next
    // tap, the same toggle the engine's own touch path gives it.
    if ([row[@"toggle"] boolValue]) control[@"trigger"] = @"hold";
    return control;
}

/// The keypad and pixel controllers relay the engine's world controls: the
/// game publishes a per-frame JSON snapshot of what it drew (ids, screen
/// fractions, keys) and this view hit-tests it, pressing the same keys
/// synthetically. Rows reload only when the geometry changed; `pressed` is
/// the engine's own latch state and changes too often to key a reload on.
- (void)reloadSnapshotForViewport:(CGSize)viewport force:(BOOL)force {
    char *json = horizon_ios_touch_controls_json();
    if (!json) return; // The game showed no touch HUD this frame; keep the rows.
    NSData *data = [NSData dataWithBytes:json length:strlen(json)];
    free(json);
    NSDictionary *snapshot = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    NSArray<NSDictionary<NSString *, id> *> *rows =
        [snapshot isKindOfClass:NSDictionary.class] ? snapshot[@"rows"] : nil;
    if (![rows isKindOfClass:NSArray.class]) return;
    NSMutableString *signature = [NSMutableString string];
    NSMutableSet<NSString *> *pressed = [NSMutableSet set];
    NSMutableArray<NSDictionary<NSString *, id> *> *controls =
        [NSMutableArray arrayWithCapacity:rows.count];
    for (NSDictionary<NSString *, id> *row in rows) {
        NSDictionary<NSString *, id> *control = NCLRSynthSnapshotControl(row, viewport);
        if (!control) continue;
        [controls addObject:control];
        if ([row[@"pressed"] boolValue]) [pressed addObject:control[@"id"]];
        NSArray<NSNumber *> *rect = row[@"rect"];
        [signature appendFormat:@"%@|%.3f,%.3f,%.3f,%.3f|%@|%@|",
            control[@"id"],
            [rect[0] doubleValue], [rect[1] doubleValue],
            [rect[2] doubleValue], [rect[3] doubleValue],
            control[@"keys"] ?: @[], control[@"trigger"] ?: @""];
    }
    // The engine's latch state changes without moving a rect: refresh the
    // highlight set on every poll, and only reload the controls on geometry.
    _synthView.snapshotPressedIds = pressed;
    [_synthView setNeedsDisplay];
    NSString *stamp = [NSString stringWithFormat:@"%@|%@", signature, NSStringFromCGSize(viewport)];
    if (!force && [_snapshotStamp isEqualToString:stamp]) return;
    _snapshotStamp = stamp;
    _layoutSize = viewport;
    _synthView.synth.doubleTapSprintEnabled = YES;
    [_synthView reloadWithControls:controls
                          movement:@"dpad"
                       interaction:NCLRSynthSnapshotInteraction()];
    _synthView.debugHUD = _debugHUD;
}

/// The keypad's own menu grid (ESC box and menu buttons): published by the
/// engine alongside the menu pointer's draw, hit-tested natively before the
/// pointer so a keypad player can use the menu without raw engine touches.
- (void)reloadMenuButtonsForViewport:(CGSize)viewport {
    if (_importedLayout) {
        [self loadImportedLayoutForViewport:viewport];
        if (_importedLayout) {
            [_synthView reloadMenuButtons:[_importedLayout menuSynthRowsForViewport:viewport]];
            return;
        }
    }
    char *json = horizon_ios_menu_controls_json();
    if (!json) return;
    NSData *data = [NSData dataWithBytes:json length:strlen(json)];
    free(json);
    NSDictionary *snapshot = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    NSArray<NSDictionary<NSString *, id> *> *rows =
        [snapshot isKindOfClass:NSDictionary.class] ? snapshot[@"rows"] : nil;
    if (![rows isKindOfClass:NSArray.class]) return;
    NSMutableString *signature = [NSMutableString string];
    NSMutableArray<NSDictionary<NSString *, id> *> *controls =
        [NSMutableArray arrayWithCapacity:rows.count];
    for (NSDictionary<NSString *, id> *row in rows) {
        NSDictionary<NSString *, id> *control = NCLRSynthSnapshotControl(row, viewport);
        if (!control) continue;
        [controls addObject:control];
        NSArray<NSNumber *> *rect = row[@"rect"];
        [signature appendFormat:@"%@|%.3f,%.3f,%.3f,%.3f|%@|",
            control[@"id"], [rect[0] doubleValue], [rect[1] doubleValue],
            [rect[2] doubleValue], [rect[3] doubleValue], control[@"keys"] ?: @[]];
    }
    NSString *stamp = [NSString stringWithFormat:@"%@|%@", signature, NSStringFromCGSize(viewport)];
    if ([_menuStamp isEqualToString:stamp]) return;
    _menuStamp = stamp;
    [_synthView reloadMenuButtons:controls];
}

- (void)installOverlayForWindow:(UIWindow *)gameWindow {
    UIWindowScene *scene = gameWindow.windowScene;
    if (!scene) return;
    if (_overlayWindow && _overlayWindow.windowScene != scene) {
        [self flushAndHide];
        _overlayWindow = nil;
        _synthView = nil;
        _profile = nil;
        _snapshotStamp = nil;
        _menuStamp = nil;
        _importedLayout = nil;
        _importedStamp = nil;
    }
    if (!_overlayWindow) {
        NCLRKeyMouseSynthWindow *overlay = [[NCLRKeyMouseSynthWindow alloc] initWithWindowScene:scene];
        overlay.windowLevel = UIWindowLevelNormal + 2;
        overlay.backgroundColor = UIColor.clearColor;
        overlay.opaque = NO;
        overlay.frame = gameWindow.frame;
        NCLRKeyMouseSynthView *view = [[NCLRKeyMouseSynthView alloc] initWithFrame:overlay.bounds];
        view.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
        view.delegate = self;
        view.claimMode = _claimMode;
        UIViewController *root = [UIViewController new];
        root.view = view;
        overlay.rootViewController = root;
        _overlayWindow = overlay;
        _synthView = view;
        _layoutSize = CGSizeZero;
        _profileStamp = nil;
        _snapshotStamp = nil;
        _menuStamp = nil;
        _importedLayout = nil;
        _importedStamp = nil;
    }
    if (!CGRectEqualToRect(_overlayWindow.frame, gameWindow.frame)) {
        _overlayWindow.frame = gameWindow.frame;
    }
    // Let the root view match the window before asking for its hit frames.
    [_overlayWindow layoutIfNeeded];
    _synthView.frame = _overlayWindow.bounds;
    if (NCLRSynthUsesSnapshot()) {
        [self reloadSnapshotForViewport:_synthView.bounds.size force:NO];
    } else {
        [self reloadProfileForViewport:_synthView.bounds.size force:NO];
    }
    _overlayWindow.hidden = NO;
    [_synthView setNeedsDisplay];
}

- (void)refresh {
    if (!_running) return;
    // The engine only builds the snapshot while the relay can consume it:
    // keypad/pixel controller, mouse not attached (hardware mode hides the
    // touch HUD).
    horizon_ios_set_touch_snapshot_enabled(
        NCLRSynthUsesSnapshot() && GCMouse.mice.count == 0 ? 1 : 0);
    if (_suspended || _imeVisible) {
        [self flushAndHide];
        return;
    }
    // The keypad/pixel snapshot relay needs the engine's touch HUD, which
    // keyboard/mouse mode hides (the touchpad's opted-in buttons survive).
    if (NCLRSynthUsesSnapshot() && NCLRSynthHardwareInputAttached()) {
        [self flushAndHide];
        return;
    }
    UIWindow *gameWindow = NCLRSynthWinitWindow();
    if (!gameWindow) {
        [self flushAndHide];
        _firstWindowSeen = 0;
        return;
    }
    if (_firstWindowSeen == 0) _firstWindowSeen = CACurrentMediaTime();
    BOOL menuOpen = _menuOpen;
    if (menuOpen) {
        _sawMenu = YES;
        // A real mouse owns the menu pointer (its own cursor and look are
        // richer than this touch view's); keep the world relay below.
        if (GCMouse.mice.count > 0) {
            [self flushAndHide];
            return;
        }
        // The native menu pointer owns the menu's raw touches now: keep the
        // overlay up and let it drive the cursor, buttons and wheel, so the
        // engine only draws the cursor and never its own L/R pair.
        [self installOverlayForWindow:gameWindow];
        [self enterMenuMode];
        [self reloadMenuButtonsForViewport:_synthView.bounds.size];
        return;
    }
    [self leaveMenuMode];
    // NCLR normally opens the title first. If a build starts directly in a
    // world, still give the window a moment to settle before covering it.
    if (!_sawMenu && CACurrentMediaTime() - _firstWindowSeen < 2.5) {
        [self flushAndHide];
        return;
    }
    [self installOverlayForWindow:gameWindow];
}

@end
