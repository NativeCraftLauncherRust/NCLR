// All UIKit work and ownership stay on the main thread.
#import <UIKit/UIKit.h>
#import <math.h>

#if __IPHONE_OS_VERSION_MAX_ALLOWED >= 260000
@interface NCLRGlassFrame : UIView
@property(nonatomic, copy) NSData *payload;
@property(nonatomic) CGRect viewport;
@property(nonatomic, strong) NSTimer *expiry;
@end

@implementation NCLRGlassFrame
- (void)removeFromSuperview {
    [self.expiry invalidate];
    self.expiry = nil;
    [super removeFromSuperview];
}
@end

static __weak NCLRGlassFrame *currentFrame;

static UIView *glassGameView(void) {
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (scene.activationState != UISceneActivationStateForegroundActive ||
            ![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (!window.isKeyWindow || ![NSStringFromClass(window.class) containsString:@"Winit"]) continue;
            UIViewController *root = window.rootViewController;
            if (!root.presentedViewController) return root.viewIfLoaded;
        }
    }
    return nil;
}

static BOOL glassNumber(id n) {
    return [n isKindOfClass:NSNumber.class] && isfinite([n doubleValue]) &&
           [n doubleValue] >= 0 && [n doubleValue] <= 1;
}

API_AVAILABLE(ios(26.0))
static UIView *glassControl(NSDictionary *item, CGSize size) {
    if (![item isKindOfClass:NSDictionary.class]) return nil;
    NSArray *box = item[@"rect"];
    NSString *kind = item[@"kind"];
    NSString *text = item[@"text"] ?: @"";
    NSNumber *value = item[@"value"] ?: @0;
    if (![box isKindOfClass:NSArray.class] || box.count != 4 ||
        ![kind isKindOfClass:NSString.class] || ![text isKindOfClass:NSString.class] ||
        text.length > 256 || !glassNumber(value)) return nil;
    for (id scalar in box) if (!glassNumber(scalar)) return nil;
    CGRect rect = CGRectMake([box[0] doubleValue] * size.width, [box[1] doubleValue] * size.height,
                             [box[2] doubleValue] * size.width, [box[3] doubleValue] * size.height);
    if (CGRectIsEmpty(rect) || CGRectGetMaxX(rect) > size.width + 0.001 ||
        CGRectGetMaxY(rect) > size.height + 0.001) return nil;

    UIView *view;
    if ([kind isEqualToString:@"glass"]) {
#if __IPHONE_OS_VERSION_MAX_ALLOWED >= 270000
        UIGlassEffect *effect = [[UIGlassEffect alloc] initWithStyle:UIGlassEffectStyleRegular];
#else
        UIGlassEffect *effect = [UIGlassEffect effectWithStyle:UIGlassEffectStyleRegular];
#endif
        view = [[UIVisualEffectView alloc] initWithEffect:effect];
        view.layer.cornerCurve = kCACornerCurveContinuous;
        view.layer.cornerRadius = MIN(26, MIN(rect.size.width, rect.size.height) / 2);
        view.clipsToBounds = YES;
    } else if ([kind isEqualToString:@"label"]) {
        UILabel *label = [UILabel new];
        label.text = text;
        label.textColor = UIColor.labelColor;
        label.backgroundColor = [UIColor.systemBackgroundColor colorWithAlphaComponent:0.68];
        label.layer.cornerRadius = MIN(8, rect.size.height / 3);
        label.clipsToBounds = YES;
        label.font = [UIFont systemFontOfSize:MIN(28, MAX(11, rect.size.height * 0.62))
                                      weight:UIFontWeightMedium];
        view = label;
    } else if ([kind isEqualToString:@"button"]) {
        UIButtonConfiguration *config = [UIButtonConfiguration glassButtonConfiguration];
        config.title = text;
        view = [UIButton buttonWithConfiguration:config primaryAction:nil];
    } else if ([kind isEqualToString:@"search"]) {
        UISearchTextField *search = [UISearchTextField new];
        search.text = text;
        view = search;
    } else if ([kind isEqualToString:@"slider"]) {
        UISlider *slider = [UISlider new];
        slider.value = value.floatValue;
        view = slider;
    } else if ([kind isEqualToString:@"switch"]) {
        UISwitch *toggle = [UISwitch new];
        toggle.on = value.boolValue;
        [toggle sizeToFit];
        if (toggle.bounds.size.width > rect.size.width || toggle.bounds.size.height > rect.size.height) return nil;
        toggle.center = CGPointMake(CGRectGetMidX(rect), CGRectGetMidY(rect));
        return toggle;
    } else {
        return nil;
    }
    view.frame = rect;
    return view;
}
#endif

int32_t nclr_glass_frame(const uint8_t *bytes, size_t len) {
#if __IPHONE_OS_VERSION_MAX_ALLOWED >= 260000
    if (![NSThread isMainThread]) return 0;
    if (@available(iOS 26.0, *)) {
        NCLRGlassFrame *old = currentFrame;
        UIView *game = glassGameView();
        if (!game || CGRectIsEmpty(game.bounds) || !bytes || !len || len > 16384 ||
            UIAccessibilityIsReduceTransparencyEnabled()) {
            [old removeFromSuperview];
            return 0;
        }
        NSData *data = [NSData dataWithBytes:bytes length:len];
        if (old.superview == game && CGRectEqualToRect(old.viewport, game.bounds) &&
            [old.payload isEqualToData:data]) {
            old.expiry.fireDate = [NSDate dateWithTimeIntervalSinceNow:0.35];
            return 1;
        }
        NSArray *items = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if (![items isKindOfClass:NSArray.class] || items.count > 48) {
            [old removeFromSuperview];
            return 0;
        }
        if (!items.count) {
            [old removeFromSuperview];
            return 1;
        }
        NCLRGlassFrame *next = [[NCLRGlassFrame alloc] initWithFrame:game.bounds];
        next.userInteractionEnabled = NO;
        next.accessibilityElementsHidden = YES;
        next.viewport = game.bounds;
        next.payload = data;
        for (NSDictionary *item in items) {
            UIView *view = glassControl(item, next.bounds.size);
            if (!view) {
                [old removeFromSuperview];
                return 0;
            }
            [next addSubview:view];
        }
        [old removeFromSuperview];
        [game addSubview:next];
        currentFrame = next;
        __weak NCLRGlassFrame *weakFrame = next;
        next.expiry = [NSTimer timerWithTimeInterval:0.35 repeats:NO block:^(NSTimer *timer) {
            [weakFrame removeFromSuperview];
        }];
        [NSRunLoop.mainRunLoop addTimer:next.expiry forMode:NSRunLoopCommonModes];
        return 1;
    }
#endif
    return 0;
}
