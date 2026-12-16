#import "NCLRKeyMouseSynthHost.h"
#import "NCLRKeyMouseSynthView.h"
#import "NCLRTouchpad.h"
#import <UIKit/UIKit.h>
#import <GameController/GameController.h>
#import <QuartzCore/QuartzCore.h>

extern void horizon_ios_synthetic_key(uint16_t usage, int pressed, int repeat);
extern void horizon_ios_synthetic_mouse_button(int button, int pressed);
extern void horizon_ios_hardware_mouse_position(double x, double y);
extern void horizon_ios_hardware_mouse_button(int button, int pressed);
extern void horizon_ios_hardware_mouse_scroll(double dx, double dy);
extern void horizon_ios_add_motion(double dx, double dy);
extern int horizon_ios_menu_open(void);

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
    NSString *_profileStamp;
    CGSize _layoutSize;
}
@property (nonatomic, strong, nullable) NCLRKeyMouseSynthWindow *overlayWindow;
@property (nonatomic, strong, nullable) NCLRKeyMouseSynthView *synthView;
@property (nonatomic, strong, nullable) NCLRTouchpadProfile *profile;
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
        enabled = !forcedOff && !NCLRSynthFlagFile(@"disable-native-synth.txt") &&
            !NCLRSynthTouchControllerEnabled();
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
    return [NSString stringWithFormat:@"%@|%@|%@|%@", profile.movement, profile.interaction,
            @(date.timeIntervalSince1970), size];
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
    [_timer invalidate];
    _timer = nil;
    [self removeObservers];
    [self flushAndHide];
    _overlayWindow.hidden = YES;
    _overlayWindow = nil;
    _synthView = nil;
    _profile = nil;
    _profileStamp = nil;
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
    if (_synthView) {
        // resetSynth emits every release through the delegate as it walks the
        // press bookkeeping.
        [_synthView resetSynth];
    }
    _overlayWindow.hidden = YES;
}

- (void)reloadProfileForViewport:(CGSize)viewport force:(BOOL)force {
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
    [_synthView reloadWithControls:records movement:profile.movement interaction:profile.interaction];
    _synthView.debugHUD = _debugHUD;
}

- (void)installOverlayForWindow:(UIWindow *)gameWindow {
    UIWindowScene *scene = gameWindow.windowScene;
    if (!scene) return;
    if (_overlayWindow && _overlayWindow.windowScene != scene) {
        [self flushAndHide];
        _overlayWindow = nil;
        _synthView = nil;
        _profile = nil;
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
        UIViewController *root = [UIViewController new];
        root.view = view;
        overlay.rootViewController = root;
        _overlayWindow = overlay;
        _synthView = view;
        _layoutSize = CGSizeZero;
        _profileStamp = nil;
    }
    if (!CGRectEqualToRect(_overlayWindow.frame, gameWindow.frame)) {
        _overlayWindow.frame = gameWindow.frame;
    }
    // Let the root view match the window before asking for its hit frames.
    [_overlayWindow layoutIfNeeded];
    _synthView.frame = _overlayWindow.bounds;
    [self reloadProfileForViewport:_synthView.bounds.size force:NO];
    _overlayWindow.hidden = NO;
    [_synthView setNeedsDisplay];
}

- (void)refresh {
    if (!_running) return;
    if (_suspended || _imeVisible) {
        [self flushAndHide];
        return;
    }
    // A real keyboard or mouse keeps the existing winit/GameController path:
    // it is richer than this touch view and must not be second-guessed.
    if (GCKeyboard.coalescedKeyboard != nil || GCMouse.mice.count > 0) {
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
    BOOL menuOpen = horizon_ios_menu_open() != 0;
    if (menuOpen) {
        _sawMenu = YES;
        [self flushAndHide];
        return;
    }
    // NCLR normally opens the title first. If a build starts directly in a
    // world, still give the window a moment to settle before covering it.
    if (!_sawMenu && CACurrentMediaTime() - _firstWindowSeen < 2.5) {
        [self flushAndHide];
        return;
    }
    [self installOverlayForWindow:gameWindow];
}

@end
