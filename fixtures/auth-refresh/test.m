#import <Foundation/Foundation.h>
#import "NCLRAuthSession.h"
#include <assert.h>
#include <stdio.h>

static NSString *Mode;
static NSMutableDictionary<NSString *, NSNumber *> *Requests;
static NSString *LastRefreshBody;

static NSData *RequestBody(NSURLRequest *request) {
    if (request.HTTPBody.length) return request.HTTPBody;
    NSInputStream *stream = request.HTTPBodyStream;
    if (!stream) return nil;
    [stream open];
    NSMutableData *data = [NSMutableData data];
    uint8_t buffer[4096];
    NSInteger read;
    while ((read = [stream read:buffer maxLength:sizeof(buffer)]) > 0) {
        [data appendBytes:buffer length:(NSUInteger)read];
    }
    [stream close];
    return data;
}

@interface NCLRAuthStub : NSURLProtocol
@end

@implementation NCLRAuthStub
+ (BOOL)canInitWithRequest:(NSURLRequest *)request { return YES; }
+ (NSURLRequest *)canonicalRequestForRequest:(NSURLRequest *)request { return request; }

- (void)startLoading {
    NSURLRequest *request = self.request;
    NSString *key = [NSString stringWithFormat:@"%@%@", request.URL.host, request.URL.path];
    @synchronized (Requests) {
        Requests[key] = @(Requests[key].unsignedIntegerValue + 1);
        if ([request.URL.host isEqualToString:@"login.microsoftonline.com"]) {
            LastRefreshBody = [[NSString alloc] initWithData:RequestBody(request) encoding:NSUTF8StringEncoding];
        }
    }
    if ([Mode isEqualToString:@"network"] && [request.URL.host isEqualToString:@"login.microsoftonline.com"]) {
        [self.client URLProtocol:self didFailWithError:[NSError errorWithDomain:NSURLErrorDomain
            code:NSURLErrorNotConnectedToInternet userInfo:nil]];
        return;
    }
    NSInteger status = 200;
    id json = @{};
    if ([request.URL.host isEqualToString:@"login.microsoftonline.com"]) {
        if ([Mode isEqualToString:@"invalid-grant"]) {
            status = 400;
            json = @{@"error": @"invalid_grant", @"error_description": @"authorization expired"};
        } else if ([Mode isEqualToString:@"unavailable"]) {
            status = 503;
            json = @{@"error": @"temporarily_unavailable"};
        } else if ([Mode isEqualToString:@"malformed"]) {
            json = @{@"unexpected": @"response"};
        } else {
            json = @{@"access_token": @"msa-new", @"refresh_token": @"rotated-refresh"};
            if ([Mode isEqualToString:@"no-rotation"]) {
                json = @{@"access_token": @"msa-new"};
            }
        }
    } else if ([request.URL.host isEqualToString:@"user.auth.xboxlive.com"]) {
        json = @{@"Token": @"xbl-token", @"DisplayClaims": @{@"xui": @[@{@"uhs": @"user-hash"}]}};
    } else if ([request.URL.host isEqualToString:@"xsts.auth.xboxlive.com"]) {
        json = @{@"Token": @"xsts-token"};
        if ([Mode isEqualToString:@"xsts-401"]) {
            status = 401;
            json = @{@"XErr": @"2148916233", @"Message": @"expired"};
        } else if ([Mode isEqualToString:@"xsts-403"]) {
            status = 403;
            json = @{@"XErr": @"2148916238", @"Message": @"This account does not own Minecraft"};
        }
    } else if ([request.URL.path isEqualToString:@"/authentication/login_with_xbox"]) {
        json = @{@"access_token": @"minecraft-new"};
        if ([Mode isEqualToString:@"minecraft-403"]) {
            status = 403;
            json = @{@"errorMessage": @"Invalid app registration"};
        }
    } else if ([request.URL.path isEqualToString:@"/minecraft/profile"]) {
        json = @{@"id": @"069a79f444e94726a5befca90e38aaf5", @"name": @"Notch", @"skins": @[]};
    }
    NSData *body = [NSJSONSerialization dataWithJSONObject:json options:0 error:nil];
    NSHTTPURLResponse *response = [[NSHTTPURLResponse alloc] initWithURL:request.URL
        statusCode:status HTTPVersion:@"HTTP/1.1" headerFields:@{@"Content-Type": @"application/json"}];
    [self.client URLProtocol:self didReceiveResponse:response cacheStoragePolicy:NSURLCacheStorageNotAllowed];
    [self.client URLProtocol:self didLoadData:body];
    [self.client URLProtocolDidFinishLoading:self];
}

- (void)stopLoading {}
@end

static NSString *JWT(NSDictionary *claims) {
    NSData *payload = [NSJSONSerialization dataWithJSONObject:claims options:0 error:nil];
    NSString *encoded = [payload base64EncodedStringWithOptions:0];
    encoded = [encoded stringByReplacingOccurrencesOfString:@"+" withString:@"-"];
    encoded = [encoded stringByReplacingOccurrencesOfString:@"/" withString:@"_"];
    encoded = [encoded stringByReplacingOccurrencesOfString:@"=" withString:@""];
    return [[@"header." stringByAppendingString:encoded] stringByAppendingString:@".signature"];
}

static NCLRAuthSession *Session(void) {
    NSURLSessionConfiguration *config = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    config.protocolClasses = @[NCLRAuthStub.class];
    return [[NCLRAuthSession alloc] initWithURLSession:[NSURLSession sessionWithConfiguration:config]];
}

static void Renew(BOOL preserve, void (^check)(NCLRAuthSessionResult *, NSError *)) {
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    NCLRAuthSession *auth = Session();
    [auth renewWithRefreshToken:@"old-refresh" clientId:@"client-id" preserveTokens:preserve
        completion:^(NCLRAuthSessionResult *result, NSError *error) {
        check(result, error);
        dispatch_semaphore_signal(done);
    }];
    long waited = dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC));
    if (waited != 0) {
        fprintf(stderr, "renewal timed out: requests=%lu\n", (unsigned long)Requests.count);
        fflush(stderr);
        abort();
    }
}

int main(void) {
    @autoreleasepool {
        NSTimeInterval now = NSDate.date.timeIntervalSince1970;
        assert([NCLRAuthSession token:JWT(@{@"exp": @(now - 1)}) expiresWithin:60]);
        assert([NCLRAuthSession token:JWT(@{@"exp": @(now + 30)}) expiresWithin:60]);
        assert(![NCLRAuthSession token:JWT(@{@"exp": @(now + 3600)}) expiresWithin:60]);
        assert(![NCLRAuthSession token:@"opaque-token" expiresWithin:60]);
        assert(![NCLRAuthSession token:JWT(@{@"sub": @"no-expiry"}) expiresWithin:60]);
        assert(![NCLRAuthSession token:@"broken.payload" expiresWithin:60]);
        assert([NCLRAuthSession expirationOfToken:JWT(@{@"exp": @1234})] == 1234);

        Requests = [NSMutableDictionary dictionary];
        Mode = @"success";
        Renew(YES, ^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!error && result);
            assert([result.microsoftAccessToken isEqualToString:@"msa-new"]);
            assert([result.refreshToken isEqualToString:@"rotated-refresh"]);
            assert(result.playerName.length == 0);
        });
        assert(Requests[@"login.microsoftonline.com/consumers/oauth2/v2.0/token"].unsignedIntegerValue == 1);
        assert(Requests.count == 1);
        assert([LastRefreshBody containsString:@"grant_type=refresh_token"]);
        assert([LastRefreshBody containsString:@"client_id=client-id"]);
        assert([LastRefreshBody containsString:@"refresh_token=old-refresh"]);

        Mode = @"no-rotation";
        Renew(YES, ^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!error && [result.refreshToken isEqualToString:@"old-refresh"]);
        });

        Mode = @"invalid-grant";
        Renew(YES, ^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!result && error.code == NCLRAuthSessionErrorAuthorizationRequired);
            assert([error.localizedDescription isEqualToString:@"authorization expired"]);
        });

        Mode = @"unavailable";
        Renew(YES, ^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!result && error.code == NCLRAuthSessionErrorServerOrNetwork);
        });

        Mode = @"network";
        Renew(YES, ^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!result && error.code == NCLRAuthSessionErrorServerOrNetwork);
        });

        Mode = @"malformed";
        Renew(YES, ^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!result && error.code == NCLRAuthSessionErrorInvalidResponse);
        });

        Mode = @"minecraft-403";
        Renew(NO, ^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!result && error.code == NCLRAuthSessionErrorInvalidResponse);
        });

        Mode = @"xsts-403";
        Renew(NO, ^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!result && error.code == NCLRAuthSessionErrorInvalidResponse);
        });

        Mode = @"xsts-401";
        Renew(NO, ^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!result && error.code == NCLRAuthSessionErrorExchangeRejected);
        });

        Requests = [NSMutableDictionary dictionary];
        Mode = @"success";
        Renew(NO, ^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!error && [result.accessToken isEqualToString:@"minecraft-new"]);
            assert([result.refreshToken isEqualToString:@"rotated-refresh"]);
            assert([result.microsoftAccessToken isEqualToString:@"msa-new"]);
            assert([result.playerName isEqualToString:@"Notch"]);
            assert([result.uuid isEqualToString:@"069a79f444e94726a5befca90e38aaf5"]);
        });
        assert(Requests.count == 5);

        Requests = [NSMutableDictionary dictionary];
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [Session() renewWithRefreshToken:@"" clientId:@"client-id" preserveTokens:YES
            completion:^(NCLRAuthSessionResult *result, NSError *error) {
            assert(!result && error.code == NCLRAuthSessionErrorAuthorizationRequired);
            dispatch_semaphore_signal(done);
        }];
        assert(dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)) == 0);
        assert(Requests.count == 0);
        puts("PASS JWT expiry, refresh form, rotation, full exchange, and classified failures");
    }
    return 0;
}
