#import <Foundation/Foundation.h>
#import "NCLRJavaDependencies.h"
#import "NCLRResourceDownloader.h"
#include <assert.h>

static NSString *const HelloSHA1 = @"aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d";
static NSString *const Official = @"resources.download.minecraft.net";
static NSString *const Mirror = @"bmclapi2.bangbang93.com";
static NSMutableDictionary<NSString *, NSNumber *> *requests;

@interface NCLRDownloadStub : NSURLProtocol
@end

@implementation NCLRDownloadStub
+ (BOOL)canInitWithRequest:(NSURLRequest *)request { return YES; }
+ (NSURLRequest *)canonicalRequestForRequest:(NSURLRequest *)request { return request; }
- (void)startLoading {
    NSString *path = self.request.URL.lastPathComponent;
    NSString *host = self.request.URL.host;
    NSString *key = [NSString stringWithFormat:@"%@/%@", host, path];
    NSUInteger attempt;
    @synchronized (requests) {
        attempt = requests[key].unsignedIntegerValue + 1;
        requests[key] = @(attempt);
    }
    // No delegate result until the test cancels this transfer.
    if ([path isEqualToString:@"hang"]) return;
    NSInteger status = 200;
    NSDictionary *headers = @{};
    NSString *body = @"hello";
    if ([host isEqualToString:Mirror] && [path isEqualToString:@"rate"]) {
        status = 429;
        headers = @{@"Retry-After": @"120"};
    } else if ([path isEqualToString:@"retry"] && attempt == 1) {
        status = 503;
        headers = @{@"Retry-After": @"1"};
    } else if ([path isEqualToString:@"missing"]) {
        status = 404;
    } else if ([path isEqualToString:@"wrong"]) {
        body = @"world";
    }
    NSHTTPURLResponse *response = [[NSHTTPURLResponse alloc] initWithURL:self.request.URL
        statusCode:status HTTPVersion:@"HTTP/1.1" headerFields:headers];
    [self.client URLProtocol:self didReceiveResponse:response cacheStoragePolicy:NSURLCacheStorageNotAllowed];
    [self.client URLProtocol:self didLoadData:[body dataUsingEncoding:NSUTF8StringEncoding]];
    [self.client URLProtocolDidFinishLoading:self];
}
- (void)stopLoading {}
@end

static NSURL *AssetURL(NSString *path) {
    return [NSURL URLWithString:[NSString stringWithFormat:@"https://%@/aa/%@", Official, path]];
}

static NCLRResourceDownloader *MakeDownloader(void) {
    NSURLSessionConfiguration *config = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    config.protocolClasses = @[NCLRDownloadStub.class];
    config.HTTPMaximumConnectionsPerHost = 64;
    return [[NCLRResourceDownloader alloc] initWithConfiguration:config];
}

static NSData *Fetch(NCLRResourceDownloader *downloader, NSString *name, NSString *path,
                     BOOL preferMirror, BOOL *usedMirror, NSError **error) {
    return [downloader fetchResource:AssetURL(name) toPath:path sha1:HelloSHA1 size:@5
                       preferMirror:preferMirror usedMirror:usedMirror progress:nil error:error];
}

static void CheckJavaCache(NSString *folder, NCLRResourceDownloader *downloader) {
    NSString *cache = [folder stringByAppendingPathComponent:@".nclr-cache"];
    NSString *client = [cache stringByAppendingPathComponent:@"client.jar"];
    NSString *lib = [cache stringByAppendingPathComponent:@"libraries/org/example/java-lib.jar"];
    NSString *extra = [cache stringByAppendingPathComponent:@"libraries/org/example/stale.jar"];
    NSFileManager *files = NSFileManager.defaultManager;
    assert([files createDirectoryAtPath:lib.stringByDeletingLastPathComponent
           withIntermediateDirectories:YES attributes:nil error:NULL]);
    NSData *hello = [@"hello" dataUsingEncoding:NSUTF8StringEncoding];
    assert([hello writeToFile:client atomically:YES]);
    assert([hello writeToFile:extra atomically:YES]);
    NSDictionary *clientEntry = @{@"url": @"https://piston-data.mojang.com/client.jar", @"sha1": HelloSHA1, @"size": @5};
    NSDictionary *libEntry = @{@"url": @"https://libraries.minecraft.net/java-lib.jar", @"sha1": HelloSHA1, @"size": @5,
                               @"path": @"org/example/java-lib.jar"};

    __block NSUInteger prepared = 0;
    __block float previousEnd = 0;
    NCLRPrepareJavaFile prepare = ^BOOL(NSString *path, NSDictionary *entry, float start, float end, NSString **reason) {
        assert([path isEqual:client] || [path isEqual:lib]);
        assert(start == previousEnd && end > start && end <= 1.0f);
        previousEnd = end;
        prepared++;
        if (NCLRResourceReadVerified(path, entry[@"sha1"], entry[@"size"])) return YES;
        NSError *error = nil;
        NSData *downloaded = [downloader fetchResource:[NSURL URLWithString:entry[@"url"]] toPath:path
            sha1:entry[@"sha1"] size:entry[@"size"] preferMirror:NO usedMirror:NULL progress:nil error:&error];
        if (reason) *reason = error.localizedDescription;
        return downloaded != nil;
    };
    NSData *manifest = [NSJSONSerialization dataWithJSONObject:@{
        @"game": @"26.3", @"client": clientEntry, @"libraries": @[libEntry]
    } options:0 error:NULL];
    assert(!NCLRPrepareJavaDependencies(manifest, cache, prepare));
    assert(prepared == 2 && previousEnd == 1.0f);
    assert(!requests[@"piston-data.mojang.com/client.jar"]);
    assert(requests[@"libraries.minecraft.net/java-lib.jar"].intValue == 1);

    previousEnd = 0;
    assert(!NCLRPrepareJavaDependencies(manifest, cache, prepare));
    assert(requests[@"libraries.minecraft.net/java-lib.jar"].intValue == 1);
    assert([[NSData dataWithContentsOfFile:extra] isEqual:hello]);

    assert([[@"world" dataUsingEncoding:NSUTF8StringEncoding] writeToFile:client atomically:YES]);
    assert([[@"world" dataUsingEncoding:NSUTF8StringEncoding] writeToFile:lib atomically:YES]);
    previousEnd = 0;
    assert(!NCLRPrepareJavaDependencies(manifest, cache, prepare));
    assert(requests[@"piston-data.mojang.com/client.jar"].intValue == 1);
    assert(requests[@"libraries.minecraft.net/java-lib.jar"].intValue == 2);
    assert([[NSData dataWithContentsOfFile:client] isEqual:hello]);
    assert([[NSData dataWithContentsOfFile:lib] isEqual:hello]);

    NSUInteger beforeInvalid = prepared;
    NSMutableDictionary *badEntry = [libEntry mutableCopy];
    badEntry[@"path"] = @"../outside.jar";
    NSData *badManifest = [NSJSONSerialization dataWithJSONObject:@{
        @"game": @"26.3", @"client": clientEntry, @"libraries": @[libEntry, badEntry]
    } options:0 error:NULL];
    assert(NCLRPrepareJavaDependencies(badManifest, cache, prepare).length > 0);
    assert(prepared == beforeInvalid);
    puts("PASS Java upgrade cache, offline reuse, corrupt dependency repair, and manifest validation");
}

int main(int argc, char **argv) {
    assert(argc == 2);
    @autoreleasepool {
        NSString *folder = [NSString stringWithUTF8String:argv[1]];
        requests = [NSMutableDictionary new];
        NCLRResourceDownloader *downloader = MakeDownloader();
        BOOL mirror = YES;
        NSError *error = nil;
        assert(Fetch(downloader, @"official", nil, NO, &mirror, &error).length == 5 && !mirror);
        assert(!requests[[Mirror stringByAppendingString:@"/official"]]);
        assert(Fetch(downloader, @"mirror", nil, YES, &mirror, &error).length == 5 && mirror);
        assert(Fetch(downloader, @"rate", nil, YES, &mirror, &error).length == 5 && !mirror);
        assert(requests[[Mirror stringByAppendingString:@"/rate"]].intValue == 1);
        assert(Fetch(downloader, @"cooldown", nil, YES, &mirror, &error).length == 5 && !mirror);
        assert(!requests[[Mirror stringByAppendingString:@"/cooldown"]]);

        NSTimeInterval start = NSProcessInfo.processInfo.systemUptime;
        assert(Fetch(downloader, @"retry", nil, NO, NULL, &error).length == 5);
        assert(NSProcessInfo.processInfo.systemUptime - start >= 1.0);
        assert(requests[[Official stringByAppendingString:@"/retry"]].intValue == 2);

        NSString *invalid = [folder stringByAppendingPathComponent:@"invalid"];
        assert(!Fetch(downloader, @"missing", invalid, NO, NULL, &error));
        assert(error.code == 404 && requests[[Official stringByAppendingString:@"/missing"]].intValue == 1);
        assert(!Fetch(downloader, @"wrong", invalid, NO, NULL, &error));
        assert([error.localizedDescription containsString:@"SHA-1"]);
        assert(![NSFileManager.defaultManager fileExistsAtPath:invalid]);
        NSString *valid = [folder stringByAppendingPathComponent:@"valid"];
        assert(Fetch(downloader, @"verified", valid, NO, NULL, &error));
        assert([[NSData dataWithContentsOfFile:valid] isEqualToData:[@"hello" dataUsingEncoding:NSUTF8StringEncoding]]);
        CheckJavaCache(folder, downloader);

        NSOperationQueue *queue = [NSOperationQueue new];
        queue.maxConcurrentOperationCount = 64;
        for (NSUInteger i = 0; i < 128; i++) {
            [queue addOperationWithBlock:^{
                NSString *name = [NSString stringWithFormat:@"parallel-%lu", (unsigned long)i];
                assert(Fetch(downloader, name, nil, NO, NULL, NULL).length == 5);
            }];
        }
        [queue waitUntilAllOperationsAreFinished];

        __block BOOL reported = NO;
        dispatch_semaphore_t active = dispatch_semaphore_create(0);
        dispatch_group_t pending = dispatch_group_create();
        dispatch_group_async(pending, dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0), ^{
            NSError *cancelled = nil;
            NSData *data = [downloader fetchResource:AssetURL(@"hang") toPath:invalid sha1:HelloSHA1 size:@5
                preferMirror:NO usedMirror:NULL progress:^(unsigned long long bytes, NSString *host) {
                    assert(bytes == 0 && [host isEqualToString:Official]);
                    if (!reported) {
                        reported = YES;
                        dispatch_semaphore_signal(active);
                    }
                } error:&cancelled];
            assert(!data && cancelled.code == NSURLErrorCancelled);
        });
        assert(!dispatch_semaphore_wait(active, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)));
        [downloader invalidate];
        assert(!dispatch_group_wait(pending, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)));
        assert(![NSFileManager.defaultManager fileExistsAtPath:invalid]);
        puts("PASS source selection, retry/cooldown, integrity, 64-way queue, and cancellation");
    }
    return 0;
}
