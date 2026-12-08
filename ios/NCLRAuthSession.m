#import "NCLRAuthSession.h"

NSString *const NCLRAuthSessionErrorDomain = @"NCLRAuthSessionErrorDomain";

static NSString *NCLRAuthPercentEncode(NSString *value) {
    NSCharacterSet *allowed = [NSCharacterSet characterSetWithCharactersInString:
        @"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~"];
    return [value stringByAddingPercentEncodingWithAllowedCharacters:allowed];
}

static NSString *NCLRAuthForm(NSDictionary *values) {
    NSMutableArray<NSString *> *fields = [NSMutableArray array];
    for (NSString *key in [[values allKeys] sortedArrayUsingSelector:@selector(compare:)]) {
        id value = values[key];
        if (![value isKindOfClass:NSString.class]) continue;
        [fields addObject:[NSString stringWithFormat:@"%@=%@",
            NCLRAuthPercentEncode(key), NCLRAuthPercentEncode(value)]];
    }
    return [fields componentsJoinedByString:@"&"];
}

@interface NCLRAuthSession ()
@property (nonatomic, strong) NSURLSession *session;
@end

@implementation NCLRAuthSessionResult
@end

@implementation NCLRAuthSession

+ (NSTimeInterval)expirationOfToken:(NSString *)token {
    NSArray<NSString *> *parts = [token componentsSeparatedByString:@"."];
    if (parts.count != 3) return 0;
    NSString *payload = [[parts[1] stringByReplacingOccurrencesOfString:@"-" withString:@"+"]
        stringByReplacingOccurrencesOfString:@"_" withString:@"/"];
    NSUInteger padded = ((payload.length + 3) / 4) * 4;
    payload = [payload stringByPaddingToLength:padded withString:@"=" startingAtIndex:0];
    NSData *data = [[NSData alloc] initWithBase64EncodedString:payload options:0];
    id claims = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    if (![claims isKindOfClass:NSDictionary.class]) return 0;
    id expiry = claims[@"exp"];
    if ([expiry respondsToSelector:@selector(doubleValue)]) {
        NSTimeInterval value = [expiry doubleValue];
        return value > 0 ? value : 0;
    }
    return 0;
}

+ (BOOL)token:(NSString *)token expiresWithin:(NSTimeInterval)seconds {
    NSTimeInterval expiry = [self expirationOfToken:token];
    return expiry > 0 && expiry <= NSDate.date.timeIntervalSince1970 + seconds;
}

- (instancetype)initWithURLSession:(NSURLSession *)session {
    self = [super init];
    if (self) _session = session;
    return self;
}

- (NSError *)errorWithCode:(NCLRAuthSessionErrorCode)code message:(NSString *)message {
    return [NSError errorWithDomain:NCLRAuthSessionErrorDomain code:code
        userInfo:@{NSLocalizedDescriptionKey: message}];
}

- (NSError *)authorizationError:(NSString *)message {
    return [self errorWithCode:NCLRAuthSessionErrorAuthorizationRequired
        message:message ?: @"Microsoft 授权已失效，请重新登录。"];
}

- (NSError *)exchangeRejectedError:(NSString *)message {
    return [self errorWithCode:NCLRAuthSessionErrorExchangeRejected
        message:message ?: @"账号授权无法完成，请重新登录。"];
}

- (NSError *)serverError:(NSString *)message {
    return [self errorWithCode:NCLRAuthSessionErrorServerOrNetwork
        message:message ?: @"认证服务暂时无法连接，请检查网络后重试。"];
}

- (NSError *)invalidResponse {
    return [self errorWithCode:NCLRAuthSessionErrorInvalidResponse
        message:@"认证服务返回了不完整的响应，请稍后重试。"];
}

- (NSError *)invalidResponse:(NSDictionary *)json {
    NSString *message = [self providerMessage:json fallback:@"认证服务返回了不完整的响应，请稍后重试。"];
    return [self errorWithCode:NCLRAuthSessionErrorInvalidResponse message:message];
}

- (void)postForm:(NSString *)urlString body:(NSString *)body
      completion:(void (^)(NSDictionary *, NSError *))completion {
    NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:[NSURL URLWithString:urlString]];
    request.HTTPMethod = @"POST";
    request.timeoutInterval = 30.0;
    request.HTTPShouldHandleCookies = NO;
    [request setValue:@"application/x-www-form-urlencoded" forHTTPHeaderField:@"Content-Type"];
    [request setValue:@"application/json" forHTTPHeaderField:@"Accept"];
    request.HTTPBody = [body dataUsingEncoding:NSUTF8StringEncoding];
    [[self.session dataTaskWithRequest:request completionHandler:^(NSData *data, NSURLResponse *response,
                                                                  NSError *networkError) {
        if (networkError) {
            completion(nil, [self serverError:networkError.localizedDescription]);
            return;
        }
        NSInteger status = [(NSHTTPURLResponse *)response statusCode];
        id json = data.length ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        if (![json isKindOfClass:NSDictionary.class]) {
            if (status < 200 || status >= 300) {
                completion(nil, [self serverError:
                    [NSString stringWithFormat:@"认证服务返回 HTTP %ld，请稍后重试。", (long)status]]);
            } else {
                completion(nil, [self invalidResponse]);
            }
            return;
        }
        completion(json, nil);
    }] resume];
}

- (void)postJSON:(NSString *)urlString body:(NSDictionary *)body
       completion:(void (^)(NSDictionary *, NSInteger, NSError *))completion {
    NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:[NSURL URLWithString:urlString]];
    request.HTTPMethod = @"POST";
    request.timeoutInterval = 30.0;
    request.HTTPShouldHandleCookies = NO;
    [request setValue:@"application/json" forHTTPHeaderField:@"Content-Type"];
    [request setValue:@"application/json" forHTTPHeaderField:@"Accept"];
    request.HTTPBody = [NSJSONSerialization dataWithJSONObject:body options:0 error:nil];
    [[self.session dataTaskWithRequest:request completionHandler:^(NSData *data, NSURLResponse *response,
                                                                  NSError *networkError) {
        if (networkError) {
            completion(nil, 0, [self serverError:networkError.localizedDescription]);
            return;
        }
        NSInteger status = [(NSHTTPURLResponse *)response statusCode];
        id json = data.length ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        if (![json isKindOfClass:NSDictionary.class]) {
            completion(nil, status, status >= 200 && status < 300
                ? [self invalidResponse]
                : [self serverError:[NSString stringWithFormat:@"认证服务返回 HTTP %ld，请稍后重试。", (long)status]]);
            return;
        }
        completion(json, status, nil);
    }] resume];
}

- (NSString *)providerMessage:(NSDictionary *)json fallback:(NSString *)fallback {
    NSString *description = [json[@"error_description"] isKindOfClass:NSString.class]
        ? json[@"error_description"] : nil;
    NSString *message = [json[@"Message"] isKindOfClass:NSString.class] ? json[@"Message"] : nil;
    return description ?: message ?: fallback;
}

- (void)exchangeMicrosoftAccessToken:(NSString *)accessToken
                          completion:(void (^)(NCLRAuthSessionResult *, NSError *))completion {
    NSDictionary *xblBody = @{
        @"Properties": @{
            @"AuthMethod": @"RPS",
            @"SiteName": @"user.auth.xboxlive.com",
            @"RpsTicket": [NSString stringWithFormat:@"d=%@", accessToken],
        },
        @"RelyingParty": @"http://auth.xboxlive.com",
        @"TokenType": @"JWT",
    };
    [self postJSON:@"https://user.auth.xboxlive.com/user/authenticate" body:xblBody
        completion:^(NSDictionary *xbl, NSInteger xblStatus, NSError *xblError) {
        if (xblError) { completion(nil, xblError); return; }
        if (xblStatus == 401) {
            completion(nil, [self exchangeRejectedError:[self providerMessage:xbl
                fallback:@"Microsoft 授权已失效，请重新登录。"]]);
            return;
        }
        NSString *xblToken = [xbl[@"Token"] isKindOfClass:NSString.class] ? xbl[@"Token"] : nil;
        NSArray *xui = [xbl[@"DisplayClaims"] isKindOfClass:NSDictionary.class]
            ? xbl[@"DisplayClaims"][@"xui"] : nil;
        NSDictionary *claims = [xui isKindOfClass:NSArray.class] && xui.count ? xui.firstObject : nil;
        NSString *uhs = [claims isKindOfClass:NSDictionary.class] &&
            [claims[@"uhs"] isKindOfClass:NSString.class] ? claims[@"uhs"] : nil;
        if (xblStatus != 200 || xblToken.length == 0 || uhs.length == 0) {
            completion(nil, [self invalidResponse:xbl]);
            return;
        }
        NSDictionary *xstsBody = @{
            @"Properties": @{@"SandboxId": @"RETAIL", @"UserTokens": @[xblToken]},
            @"RelyingParty": @"rp://api.minecraftservices.com/",
            @"TokenType": @"JWT",
        };
        [self postJSON:@"https://xsts.auth.xboxlive.com/xsts/authorize" body:xstsBody
            completion:^(NSDictionary *xsts, NSInteger xstsStatus, NSError *xstsError) {
            if (xstsError) { completion(nil, xstsError); return; }
            if (xstsStatus == 401) {
                completion(nil, [self exchangeRejectedError:[self providerMessage:xsts fallback:
                    @"Xbox Live 授权已失效，请重新登录。"]]);
                return;
            }
            NSString *xstsToken = [xsts[@"Token"] isKindOfClass:NSString.class] ? xsts[@"Token"] : nil;
            if (xstsStatus != 200 || xstsToken.length == 0) {
                completion(nil, [self invalidResponse:xsts]);
                return;
            }
            NSDictionary *mcBody = @{
                @"identityToken": [NSString stringWithFormat:@"XBL3.0 x=%@;%@", uhs, xstsToken],
            };
            [self postJSON:@"https://api.minecraftservices.com/authentication/login_with_xbox" body:mcBody
                completion:^(NSDictionary *mc, NSInteger mcStatus, NSError *mcError) {
                if (mcError) { completion(nil, mcError); return; }
                if (mcStatus == 401) {
                    completion(nil, [self exchangeRejectedError:[self providerMessage:mc fallback:
                        @"Minecraft 授权已失效，请重新登录。"]]);
                    return;
                }
                NSString *mcToken = [mc[@"access_token"] isKindOfClass:NSString.class]
                    ? mc[@"access_token"] : nil;
                if (mcStatus != 200 || mcToken.length == 0) {
                    completion(nil, [self invalidResponse:mc]);
                    return;
                }
                NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:[NSURL URLWithString:
                    @"https://api.minecraftservices.com/minecraft/profile"]];
                request.timeoutInterval = 30.0;
                request.HTTPShouldHandleCookies = NO;
                [request setValue:[NSString stringWithFormat:@"Bearer %@", mcToken]
                    forHTTPHeaderField:@"Authorization"];
                [[self.session dataTaskWithRequest:request completionHandler:^(NSData *data,
                        NSURLResponse *response, NSError *profileError) {
                    if (profileError) {
                        completion(nil, [self serverError:profileError.localizedDescription]);
                        return;
                    }
                    NSInteger profileStatus = [(NSHTTPURLResponse *)response statusCode];
                    id profile = data.length ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
                    if (profileStatus == 401) {
                        completion(nil, [self exchangeRejectedError:@"Minecraft 登录已失效，请重新登录。"]);
                        return;
                    }
                    NSString *name = [profile isKindOfClass:NSDictionary.class] &&
                        [profile[@"name"] isKindOfClass:NSString.class] ? profile[@"name"] : nil;
                    NSString *uuid = [profile isKindOfClass:NSDictionary.class] &&
                        [profile[@"id"] isKindOfClass:NSString.class] ? profile[@"id"] : nil;
                    if (profileStatus != 200 || name.length == 0 || uuid.length != 32) {
                        completion(nil, [self invalidResponse]);
                        return;
                    }
                    NCLRAuthSessionResult *result = [NCLRAuthSessionResult new];
                    result.accessToken = mcToken;
                    result.playerName = name;
                    result.uuid = uuid;
                    result.profile = profile;
                    completion(result, nil);
                }] resume];
            }];
        }];
    }];
}

- (void)renewWithRefreshToken:(NSString *)refreshToken
                     clientId:(NSString *)clientId
               preserveTokens:(BOOL)preserveTokens
                   completion:(void (^)(NCLRAuthSessionResult *, NSError *))completion {
    if (refreshToken.length == 0 || clientId.length == 0) {
        completion(nil, [self authorizationError:@"保存的 Microsoft 续期凭据不完整，请重新登录。"]);
        return;
    }
    NSString *body = NCLRAuthForm(@{
        @"grant_type": @"refresh_token",
        @"client_id": clientId,
        @"refresh_token": refreshToken,
        @"scope": @"offline_access XboxLive.signin",
    });
    [self postForm:@"https://login.microsoftonline.com/consumers/oauth2/v2.0/token" body:body
        completion:^(NSDictionary *json, NSError *tokenError) {
        if (tokenError) { completion(nil, tokenError); return; }
        NSString *accessToken = [json[@"access_token"] isKindOfClass:NSString.class]
            ? json[@"access_token"] : nil;
        if (accessToken.length == 0) {
            NSString *code = [json[@"error"] isKindOfClass:NSString.class] ? json[@"error"] : @"";
            BOOL rejected = [code isEqualToString:@"invalid_grant"] ||
                [code isEqualToString:@"unauthorized_client"] || [code isEqualToString:@"interaction_required"];
            NSError *error;
            if (rejected) {
                error = [self authorizationError:[self providerMessage:json fallback:
                    @"Microsoft 授权已失效，请重新登录。"]];
            } else if ([code isEqualToString:@"invalid_request"]) {
                error = [self invalidResponse];
            } else if (code.length) {
                error = [self serverError:[self providerMessage:json fallback:
                    @"Microsoft 续期失败，请检查网络后重试。"]];
            } else {
                error = [self invalidResponse];
            }
            completion(nil, error);
            return;
        }
        NSString *rotatedRefreshToken = [json[@"refresh_token"] isKindOfClass:NSString.class]
            ? json[@"refresh_token"] : nil;
        if (preserveTokens && rotatedRefreshToken.length == 0) rotatedRefreshToken = refreshToken;
        NCLRAuthSessionResult *tokens = [NCLRAuthSessionResult new];
        tokens.accessToken = accessToken;
        tokens.refreshToken = rotatedRefreshToken;
        if (preserveTokens) {
            tokens.microsoftAccessToken = accessToken;
            completion(tokens, nil);
            return;
        }
        [self exchangeMicrosoftAccessToken:accessToken completion:^(NCLRAuthSessionResult *result,
                                                                   NSError *exchangeError) {
            if (exchangeError) { completion(nil, exchangeError); return; }
            result.refreshToken = rotatedRefreshToken ?: refreshToken;
            result.microsoftAccessToken = tokens.accessToken;
            completion(result, nil);
        }];
    }];
}

@end
