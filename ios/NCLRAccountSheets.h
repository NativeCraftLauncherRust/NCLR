#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

@interface NCLRAccountPalette : NSObject
@property (nonatomic, readonly) UIColor *canvasColor;
@property (nonatomic, readonly) UIColor *surfaceColor;
- (instancetype)initWithCanvas:(UIColor *)canvas surface:(UIColor *)surface
                         accent:(UIColor *)accent foreground:(UIColor *)foreground secondary:(UIColor *)secondary;
@end

@interface NCLRAccountWardrobeController : UIViewController
- (instancetype)initWithPalette:(NCLRAccountPalette *)palette
                  actionHandler:(void (^)(NSString *action, NSDictionary *values))handler;
- (void)showAccounts:(NSArray<NSDictionary *> *)accounts revealKey:(nullable NSString *)revealKey;
- (void)showAvatar:(UIImage *)avatar forAccountKey:(NSString *)key preview:(UIView *)preview;
- (void)setShowsReturnToLauncher:(BOOL)showsReturn;
@end

@interface NCLRAccountSheetController : UIViewController
- (instancetype)initWithPalette:(NCLRAccountPalette *)palette
                  actionHandler:(void (^)(NSString *action, NSDictionary *values))handler;
- (void)showPage:(NSString *)page values:(NSDictionary *)values;
- (void)showMessage:(nullable NSString *)message error:(BOOL)error;
- (void)showProgress:(double)fraction status:(nullable NSString *)status;
@end

NS_ASSUME_NONNULL_END
