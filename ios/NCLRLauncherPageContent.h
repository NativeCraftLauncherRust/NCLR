#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

@class NCLRAccountPalette;

@interface NCLRLauncherPageContent : NSObject
@property (nonatomic, readonly) UIViewController *controller;
- (instancetype)initWithPage:(NSString *)page
                     values:(NSDictionary<NSString *, id> *)values
                     colors:(NSDictionary<NSString *, UIColor *> *)colors
                     action:(void (^)(NSString *name, NSDictionary<NSString *, id> *values))action;
- (void)updateValues:(NSDictionary<NSString *, id> *)values;
@end

@interface NCLRGamePanelContent : NSObject
@property (nonatomic, readonly) UIViewController *controller;
- (instancetype)initWithValues:(NSDictionary<NSString *, id> *)values
                        colors:(NSDictionary<NSString *, UIColor *> *)colors
                        action:(void (^)(NSString *name, NSDictionary<NSString *, id> *values))action;
- (void)updateValues:(NSDictionary<NSString *, id> *)values;
@end

@interface NCLRLauncherModalToolbar : NSObject
- (instancetype)initWithTitle:(NSString *)title
                      content:(UIView *)content
                      palette:(NCLRAccountPalette *)palette
                  cancelTitle:(NSString *)cancelTitle
                 confirmTitle:(nullable NSString *)confirmTitle
            confirmIdentifier:(nullable NSString *)confirmIdentifier
                       cancel:(dispatch_block_t)cancel
                      confirm:(nullable dispatch_block_t)confirm;
- (void)attachTo:(UIViewController *)parent;
- (void)updateConfirmVisible:(BOOL)visible enabled:(BOOL)enabled;
@end

NS_ASSUME_NONNULL_END
