#import <UIKit/UIKit.h>
#import <QuartzCore/QuartzCore.h>
#import "NCLRKeyMouseSynth.h"
#import "NCLRKeyMouseSynthView.h"

// Standalone simulator harness for the native synthesizer view. It uses the
// same NCLRKeyMouseSynthView that the launcher installs over the game, but no
// engine: it paints a mock world and drives a scripted two-finger gesture so
// the synthesized key/mouse events and pressed highlights can be inspected on
// a Mac without an iPhone.

@interface NCLRSynthPreviewController : UIViewController <NCLRKeyMouseSynthViewDelegate>
@property (nonatomic, strong) NCLRKeyMouseSynthView *synthView;
@property (nonatomic, strong) CAGradientLayer *sky;
@property (nonatomic, strong) NSDictionary<NSString *, NSValue *> *frames;
@property (nonatomic, assign) BOOL demoStarted;
@end

@implementation NCLRSynthPreviewController

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.blackColor;
    self.sky = [CAGradientLayer layer];
    self.sky.colors = @[(id)[UIColor colorWithRed:0.05 green:0.15 blue:0.22 alpha:1.0].CGColor,
                        (id)[UIColor colorWithRed:0.03 green:0.08 blue:0.12 alpha:1.0].CGColor];
    self.sky.startPoint = CGPointMake(0.5, 0.0);
    self.sky.endPoint = CGPointMake(0.5, 1.0);
    [self.view.layer addSublayer:self.sky];

    NCLRKeyMouseSynthView *view = [[NCLRKeyMouseSynthView alloc] initWithFrame:self.view.bounds];
    view.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
    view.delegate = self;
    view.debugHUD = YES;
    view.drawsControlChrome = YES;
    [self.view addSubview:view];
    self.synthView = view;
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    self.sky.frame = self.view.bounds;
    self.synthView.frame = self.view.bounds;
    if (self.view.bounds.size.width > 0 && self.frames == nil) {
        [self installControls];
    }
}

- (void)installControls {
    CGRect b = self.view.bounds;
    CGFloat w = b.size.width, h = b.size.height;
    NSArray *rows = @[
        @[@"move", @"MOVE", @(40), @(h - 310), @(240), @(240)],
        @[@"sprint", @"SPRINT", @(55), @(h - 405), @(72), @(72)],
        @[@"jump", @"JUMP", @(w - 285), @(h - 240), @(95), @(95)],
        @[@"sneak", @"SNEAK", @(w - 395), @(h - 220), @(82), @(82)],
        @[@"attack", @"ATTACK", @(w - 160), @(h - 365), @(105), @(105)],
        @[@"use", @"USE", @(w - 160), @(h - 480), @(105), @(105)],
        @[@"shield", @"SHIELD", @(w - 290), @(h - 360), @(90), @(90)],
        @[@"pause", @"PAUSE", @(w - 110), @(110), @(82), @(70)],
        @[@"chat", @"CHAT", @(w - 200), @(110), @(82), @(70)],
        @[@"inventory", @"BAG", @(w - 290), @(110), @(82), @(70)],
        @[@"keyboard", @"KEYBOARD", @(w - 380), @(110), @(82), @(70)],
    ];
    NSMutableArray<NSDictionary<NSString *, id> *> *controls = [NSMutableArray array];
    NSMutableDictionary<NSString *, NSValue *> *frames = [NSMutableDictionary dictionary];
    for (NSArray *row in rows) {
        CGRect frame = CGRectMake([row[2] doubleValue], [row[3] doubleValue],
                                  [row[4] doubleValue], [row[5] doubleValue]);
        frames[row[0]] = [NSValue valueWithCGRect:frame];
        [controls addObject:@{@"id": row[0], @"label": row[1], @"frame": [NSValue valueWithCGRect:frame]}];
    }
    self.frames = frames;
    [self.synthView reloadWithControls:controls movement:@"joystick" interaction:@"crosshair"];
}

- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    if (self.demoStarted) return;
    self.demoStarted = YES;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.6 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        [self startScriptedGesture];
    });
}

- (void)startScriptedGesture {
    NSValue *move = self.frames[@"move"], *jump = self.frames[@"jump"], *attack = self.frames[@"attack"];
    if (!move || !jump || !attack) return;
    CGPoint mc = CGPointMake(CGRectGetMidX(move.CGRectValue), CGRectGetMidY(move.CGRectValue));
    NSTimeInterval now = CACurrentMediaTime();

    // Finger 1: joystick pull up-right -> W + D held.
    [self.synthView sendTouchWithIdentifier:101 phase:NCLRKeyMouseTouchBegan point:mc time:now];
    [self.synthView sendTouchWithIdentifier:101 phase:NCLRKeyMouseTouchMoved
                                      point:CGPointMake(mc.x + 84, mc.y - 92) time:now + 0.02];

    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.25 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        // Finger 2: jump button held.
        CGPoint jc = CGPointMake(CGRectGetMidX(jump.CGRectValue), CGRectGetMidY(jump.CGRectValue));
        NSTimeInterval t = CACurrentMediaTime();
        [self.synthView sendTouchWithIdentifier:102 phase:NCLRKeyMouseTouchBegan point:jc time:t];
        // Finger 3: attack button held.
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.25 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            CGPoint ac = CGPointMake(CGRectGetMidX(attack.CGRectValue), CGRectGetMidY(attack.CGRectValue));
            [self.synthView sendTouchWithIdentifier:103 phase:NCLRKeyMouseTouchBegan point:ac time:CACurrentMediaTime()];
            // Finger 4: a look drag on the empty middle of the mock world.
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.30 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
                CGPoint start = CGPointMake(self.view.bounds.size.width * 0.48, self.view.bounds.size.height * 0.48);
                NSTimeInterval s = CACurrentMediaTime();
                [self.synthView sendTouchWithIdentifier:104 phase:NCLRKeyMouseTouchBegan point:start time:s];
                [self.synthView sendTouchWithIdentifier:104 phase:NCLRKeyMouseTouchMoved
                                                  point:CGPointMake(start.x + 36, start.y - 14) time:s + 0.02];
                [self.synthView sendTouchWithIdentifier:104 phase:NCLRKeyMouseTouchMoved
                                                  point:CGPointMake(start.x + 72, start.y - 30) time:s + 0.04];
                // Keep all fingers down for the screenshot; lift cleanly after
                // a few seconds and restart so the app is also a loop.
                dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(4.5 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
                    [self releaseGesture];
                    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.8 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
                        [self startScriptedGesture];
                    });
                });
            });
        });
    });
}

- (void)releaseGesture {
    NSTimeInterval t = CACurrentMediaTime();
    NSValue *move = self.frames[@"move"], *jump = self.frames[@"jump"], *attack = self.frames[@"attack"];
    CGPoint mc = CGPointMake(CGRectGetMidX(move.CGRectValue), CGRectGetMidY(move.CGRectValue));
    CGPoint jc = CGPointMake(CGRectGetMidX(jump.CGRectValue), CGRectGetMidY(jump.CGRectValue));
    CGPoint ac = CGPointMake(CGRectGetMidX(attack.CGRectValue), CGRectGetMidY(attack.CGRectValue));
    [self.synthView sendTouchWithIdentifier:104 phase:NCLRKeyMouseTouchEnded
                                      point:CGPointMake(self.view.bounds.size.width * 0.48 + 72, self.view.bounds.size.height * 0.48 - 30) time:t];
    [self.synthView sendTouchWithIdentifier:103 phase:NCLRKeyMouseTouchEnded point:ac time:t + 0.01];
    [self.synthView sendTouchWithIdentifier:102 phase:NCLRKeyMouseTouchEnded point:jc time:t + 0.02];
    [self.synthView sendTouchWithIdentifier:101 phase:NCLRKeyMouseTouchEnded point:mc time:t + 0.03];
}

- (void)synthView:(NCLRKeyMouseSynthView *)view didEmitEvent:(NCLRKeyMouseEvent *)event {
    (void)view;
    NSLog(@"[preview] type=%ld usage=0x%02X button=%ld down=%d point=(%.0f,%.0f) delta=(%.1f,%.1f)",
          (long)event.type, event.usage, (long)event.button, event.isDown,
          event.point.x, event.point.y, event.dx, event.dy);
}

- (void)synthViewDidRequestKeyboard:(NCLRKeyMouseSynthView *)view {
    (void)view;
    NSLog(@"[preview] keyboard requested");
}

@end

@interface NCLRPreviewAppDelegate : UIResponder <UIApplicationDelegate>
@property (nonatomic, strong) UIWindow *window;
@end

@implementation NCLRPreviewAppDelegate
- (BOOL)application:(UIApplication *)application didFinishLaunchingWithOptions:(NSDictionary *)launchOptions {
    (void)application; (void)launchOptions;
    self.window = [[UIWindow alloc] initWithFrame:UIScreen.mainScreen.bounds];
    self.window.backgroundColor = UIColor.blackColor;
    self.window.rootViewController = [NCLRSynthPreviewController new];
    [self.window makeKeyAndVisible];
    return YES;
}
@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(NCLRPreviewAppDelegate.class));
    }
}
