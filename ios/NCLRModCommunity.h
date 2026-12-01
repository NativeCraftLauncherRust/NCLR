#import <UIKit/UIKit.h>

NSDictionary *NCLRCommunityLink(NSURL *url);
BOOL NCLRShowModCommunity(UIViewController *presenter, NSString *gameHome,
                          NSDictionary *route, dispatch_block_t onChange);
void NCLRCommunityRevocations(NSString *gameHome, void (^completion)(NSArray<NSDictionary *> *));
