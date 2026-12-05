#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

@interface NCLRDownloadCenterController : UIViewController
- (instancetype)initWithGameHome:(NSString *)gameHome
                     gameVersion:(NSString *)gameVersion
                 initialCategory:(NSInteger)initialCategory
                            route:(nullable NSDictionary *)route;
+ (void)handleBackgroundSessionEvents:(NSString *)identifier
                    completionHandler:(dispatch_block_t)completionHandler;
@end

NS_ASSUME_NONNULL_END
