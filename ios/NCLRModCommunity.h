#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

typedef void (^NCLRCommunityCompletion)(NSDictionary * _Nullable value,
                                         NSString * _Nullable error);

NSDictionary * _Nullable NCLRCommunityLink(NSURL *url);
BOOL NCLRShowModCommunity(UIViewController *presenter, NSString *gameHome,
                          NSDictionary * _Nullable route, dispatch_block_t onChange);
void NCLRCommunityRevocations(NSString *gameHome,
                              void (^completion)(NSArray<NSDictionary *> *));
void NCLRCommunityCoreRequest(NSString *gameHome, NSDictionary *request,
                              NCLRCommunityCompletion completion);
void NCLRCommunityRefreshCatalog(NSString *gameHome,
                                 NCLRCommunityCompletion completion);
void NCLRCommunityInstallStaged(NSString *gameHome, NSDictionary *request,
                                dispatch_block_t willInstall, NCLRCommunityCompletion completion);
BOOL NCLRCommunityValidateResourceArchive(NSString *path, NSString * _Nullable * _Nullable error);
NSDictionary * _Nullable NCLRLocalModInfo(NSString *path);
NSDictionary *NCLRModTargetVersions(void);

NS_ASSUME_NONNULL_END
