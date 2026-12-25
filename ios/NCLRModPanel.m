#import <UIKit/UIKit.h>
#import <math.h>

// The launcher owns every view, its geometry, material and input handling.
@interface NCLRModPanel : UIVisualEffectView
@property(nonatomic, copy) NSString *owner;
@property(nonatomic, copy) NSDictionary *document;
@property(nonatomic, strong) NSTimer *expiry;
@property(nonatomic, strong) UIStackView *stack;
@property(nonatomic, strong) UIProgressView *progress;
@property(nonatomic) int32_t pending;
@end

static __weak NCLRModPanel *activePanel;

static BOOL panelText(id value, NSUInteger limit) {
    return [value isKindOfClass:NSString.class] && [value length] > 0 && [value length] <= limit;
}

static BOOL panelNumber(id value) {
    return [value isKindOfClass:NSNumber.class] &&
        CFGetTypeID((__bridge CFTypeRef)value) != CFBooleanGetTypeID() &&
        isfinite([value doubleValue]);
}

static BOOL validDocument(NSDictionary *doc) {
    if (![doc isKindOfClass:NSDictionary.class]) return NO;
    if (!doc.count) return YES;
    NSSet *keys = [NSSet setWithArray:@[@"version", @"title", @"summary", @"rows", @"progress", @"actions"]];
    for (NSString *key in doc) if (![keys containsObject:key]) return NO;
    if (!panelNumber(doc[@"version"]) || [doc[@"version"] doubleValue] != 1 ||
        !panelText(doc[@"title"], 96)) return NO;
    if (doc[@"summary"] && !panelText(doc[@"summary"], 512)) return NO;
    for (NSString *key in @[@"rows", @"actions"]) {
        NSArray *items = doc[key] ?: @[];
        BOOL actions = [key isEqualToString:@"actions"];
        if (![items isKindOfClass:NSArray.class] || items.count > (actions ? 4 : 32)) return NO;
        for (id text in items) if (!panelText(text, actions ? 32 : 160)) return NO;
    }
    NSNumber *p = doc[@"progress"];
    return !p || (panelNumber(p) && p.doubleValue >= 0 && p.doubleValue <= 1);
}

@implementation NCLRModPanel
- (void)removeFromSuperview {
    [self.expiry invalidate];
    self.expiry = nil;
    self.pending = 0;
    [super removeFromSuperview];
}

- (void)selectAction:(UIButton *)sender {
    if (self == activePanel && !self.pending) self.pending = (int32_t)sender.tag;
}

- (void)addText:(NSString *)text style:(UIFontTextStyle)style {
    UILabel *label = [UILabel new];
    label.font = [UIFont preferredFontForTextStyle:style];
    label.adjustsFontForContentSizeCategory = YES;
    label.numberOfLines = 0;
    label.textColor = UIColor.labelColor;
    label.text = text;
    [self.stack addArrangedSubview:label];
}

- (void)mount:(UIView *)game owner:(NSString *)owner document:(NSDictionary *)doc {
    self.owner = owner;
    self.document = doc;
    self.layer.cornerRadius = 26;
    self.layer.cornerCurve = kCACornerCurveContinuous;
    self.clipsToBounds = YES;
    self.translatesAutoresizingMaskIntoConstraints = NO;
    self.contentView.backgroundColor = [UIColor.systemBackgroundColor colorWithAlphaComponent:0.42];
    [game addSubview:self];
    UIScrollView *scroll = [UIScrollView new];
    scroll.translatesAutoresizingMaskIntoConstraints = NO;
    [self.contentView addSubview:scroll];
    self.stack = [UIStackView new];
    self.stack.translatesAutoresizingMaskIntoConstraints = NO;
    self.stack.axis = UILayoutConstraintAxisVertical;
    self.stack.spacing = 12;
    [scroll addSubview:self.stack];
    UILayoutGuide *safe = game.safeAreaLayoutGuide;
    UILayoutGuide *content = scroll.contentLayoutGuide;
    NSLayoutConstraint *width = [self.widthAnchor constraintEqualToConstant:560];
    width.priority = UILayoutPriorityDefaultHigh;
    [NSLayoutConstraint activateConstraints:@[
        width, [self.widthAnchor constraintLessThanOrEqualToAnchor:safe.widthAnchor multiplier:0.9],
        [self.heightAnchor constraintEqualToAnchor:safe.heightAnchor multiplier:0.78],
        [self.centerXAnchor constraintEqualToAnchor:safe.centerXAnchor],
        [self.centerYAnchor constraintEqualToAnchor:safe.centerYAnchor],
        [scroll.leadingAnchor constraintEqualToAnchor:self.contentView.leadingAnchor constant:20],
        [scroll.trailingAnchor constraintEqualToAnchor:self.contentView.trailingAnchor constant:-20],
        [scroll.topAnchor constraintEqualToAnchor:self.contentView.topAnchor constant:16],
        [scroll.bottomAnchor constraintEqualToAnchor:self.contentView.bottomAnchor constant:-16],
        [self.stack.leadingAnchor constraintEqualToAnchor:content.leadingAnchor],
        [self.stack.trailingAnchor constraintEqualToAnchor:content.trailingAnchor],
        [self.stack.topAnchor constraintEqualToAnchor:content.topAnchor],
        [self.stack.bottomAnchor constraintEqualToAnchor:content.bottomAnchor],
        [self.stack.widthAnchor constraintEqualToAnchor:scroll.frameLayoutGuide.widthAnchor]
    ]];
    [self addText:[@"NCLR · " stringByAppendingString:owner] style:UIFontTextStyleCaption1];
    [self addText:doc[@"title"] style:UIFontTextStyleTitle2];
    if (doc[@"summary"]) [self addText:doc[@"summary"] style:UIFontTextStyleBody];
    if (doc[@"progress"]) {
        self.progress = [UIProgressView new];
        self.progress.progress = [doc[@"progress"] floatValue];
        [self.stack addArrangedSubview:self.progress];
    }
    for (NSString *row in doc[@"rows"]) [self addText:row style:UIFontTextStyleBody];
    NSInteger tag = 2;
    for (NSString *title in doc[@"actions"]) {
        UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
        button.tag = tag++;
        [button setTitle:title forState:UIControlStateNormal];
        [button.heightAnchor constraintGreaterThanOrEqualToConstant:44].active = YES;
        [button addTarget:self action:@selector(selectAction:) forControlEvents:UIControlEventTouchUpInside];
        [self.stack addArrangedSubview:button];
    }
    __weak NCLRModPanel *weakPanel = self;
    self.expiry = [NSTimer timerWithTimeInterval:0.5 repeats:NO block:^(NSTimer *timer) {
        [weakPanel removeFromSuperview];
    }];
    [NSRunLoop.mainRunLoop addTimer:self.expiry forMode:NSRunLoopCommonModes];
}
@end

static UIView *panelGameView(void) {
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

static UIVisualEffect *panelMaterial(void) {
    if (UIAccessibilityIsReduceTransparencyEnabled()) return nil;
#if __IPHONE_OS_VERSION_MAX_ALLOWED >= 260000
    if (@available(iOS 26.0, *)) {
#if __IPHONE_OS_VERSION_MAX_ALLOWED >= 270000
        return [[UIGlassEffect alloc] initWithStyle:UIGlassEffectStyleRegular];
#else
        return [UIGlassEffect effectWithStyle:UIGlassEffectStyleRegular];
#endif
    }
#endif
    return [UIBlurEffect effectWithStyle:UIBlurEffectStyleSystemMaterial];
}

int32_t nclr_present_mod_panel(const uint8_t *identity, size_t count, const uint8_t *bytes, size_t len) {
    if (![NSThread isMainThread] || !identity || !count || count > 256 ||
        !bytes || !len || len > 16384) return 0;
    NSString *owner = [[NSString alloc] initWithBytes:identity length:count encoding:NSUTF8StringEncoding];
    NCLRModPanel *old = activePanel;
    UIView *game = panelGameView();
    NSData *data = [NSData dataWithBytes:bytes length:len];
    NSDictionary *doc = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if (!owner.length || !validDocument(doc)) {
        [old removeFromSuperview];
        return 0;
    }
    if (!doc.count) {
        [old removeFromSuperview];
        return 1;
    }
    if (!game || game.safeAreaLayoutGuide.layoutFrame.size.width < 180 ||
        game.safeAreaLayoutGuide.layoutFrame.size.height < 120) {
        [old removeFromSuperview];
        return 0;
    }
    if (old.superview == game && [old.owner isEqualToString:owner]) {
        NSMutableDictionary *prior = [old.document mutableCopy];
        if (prior[@"progress"] && doc[@"progress"]) prior[@"progress"] = doc[@"progress"];
        if ([prior isEqualToDictionary:doc]) {
            old.expiry.fireDate = [NSDate dateWithTimeIntervalSinceNow:0.5];
            old.progress.progress = [doc[@"progress"] floatValue];
            int32_t result = old.pending;
            old.pending = 0;
            return result ?: 1;
        }
    }
    [old removeFromSuperview];
    UIVisualEffect *material = panelMaterial();
    NCLRModPanel *panel = [[NCLRModPanel alloc] initWithEffect:material];
    if (!material) panel.backgroundColor = UIColor.systemBackgroundColor;
    [panel mount:game owner:owner document:doc];
    activePanel = panel;
    return 1;
}
