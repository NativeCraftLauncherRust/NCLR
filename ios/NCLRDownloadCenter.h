#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

@class NCLRAccountPalette;

@interface NCLRVersionPacks : NSObject
+ (BOOL)autoEnabled;
+ (void)setAutoEnabled:(BOOL)enabled;
+ (void)checkUpdatesFor:(NSString *)hash hostABI:(uint32_t)hostABI;
+ (NSString *)updateStatusFor:(NSString *)hash;
+ (nullable NSString *)verifiedPath:(NSString *)hash hostABI:(uint32_t)hostABI;
+ (nullable NSArray<NSString *> *)verifiedLaunchForHash:(NSString *)hash hostABI:(uint32_t)hostABI;
+ (void)installedFrom:(UIViewController *)owner hostABI:(uint32_t)hostABI completion:(void (^)(NSString *version, NSString *hash))completion;
+ (void)chooseFrom:(UIViewController *)owner hostABI:(uint32_t)hostABI completion:(void (^)(NSString *version, NSString *hash))completion;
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
