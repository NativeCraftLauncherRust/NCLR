#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

@class NCLRAccountPalette;

@interface NCLRVersionPacks : NSObject
+ (nullable NSString *)verifiedPath:(NSString *)hash;
+ (void)chooseFrom:(UIViewController *)owner completion:(void (^)(NSString *version, NSString *hash))completion;
@end

@interface NCLRDownloadCenterController : UIViewController
- (instancetype)initWithGameHome:(NSString *)gameHome
                     resourceHome:(nullable NSString *)resourceHome
                     gameVersion:(NSString *)gameVersion
                 initialCategory:(NSInteger)initialCategory
                            route:(nullable NSDictionary *)route
                          palette:(NCLRAccountPalette *)palette;
+ (BOOL)hasPendingInstallForHome:(NSString *)home;
+ (void)handleBackgroundSessionEvents:(NSString *)identifier
                    completionHandler:(dispatch_block_t)completionHandler;
@end

NS_ASSUME_NONNULL_END
