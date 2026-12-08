#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

extern NSString *const NCLRAuthSessionErrorDomain;

typedef NS_ENUM(NSInteger, NCLRAuthSessionErrorCode) {
    NCLRAuthSessionErrorAuthorizationRequired = 1,
    NCLRAuthSessionErrorServerOrNetwork = 2,
    NCLRAuthSessionErrorInvalidResponse = 3,
    NCLRAuthSessionErrorAccountChanged = 4,
    NCLRAuthSessionErrorExchangeRejected = 5,
};

@interface NCLRAuthSessionResult : NSObject
@property (nonatomic, copy, nullable) NSString *accessToken;
@property (nonatomic, copy, nullable) NSString *refreshToken;
@property (nonatomic, copy, nullable) NSString *microsoftAccessToken;
@property (nonatomic, copy, nullable) NSString *playerName;
@property (nonatomic, copy, nullable) NSString *uuid;
@property (nonatomic, copy, nullable) NSDictionary *profile;
@end

/// Microsoft -> Xbox Live -> Minecraft exchange shared by interactive login
/// and silent renewal. This class has no Keychain or UI dependencies.
@interface NCLRAuthSession : NSObject
- (instancetype)initWithURLSession:(NSURLSession *)session;

/// Seconds since the Unix epoch, or zero when the token has no readable exp.
+ (NSTimeInterval)expirationOfToken:(NSString *)token;
+ (BOOL)token:(NSString *)token expiresWithin:(NSTimeInterval)seconds;

- (void)exchangeMicrosoftAccessToken:(NSString *)accessToken
                          completion:(void (^)(NCLRAuthSessionResult * _Nullable result,
                                               NSError * _Nullable error))completion;
- (void)renewWithRefreshToken:(NSString *)refreshToken
                     clientId:(NSString *)clientId
              preserveTokens:(BOOL)preserveTokens
                   completion:(void (^)(NCLRAuthSessionResult * _Nullable result,
                                        NSError * _Nullable error))completion;
@end

NS_ASSUME_NONNULL_END
