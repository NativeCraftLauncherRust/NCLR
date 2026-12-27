extern void *NCLREngineSymbol(const char *, void *);
#import "NCLRModCommunity.h"
#include <stdbool.h>
#include <dlfcn.h>
#include <string.h>
extern void *NCLRFrameworkForHome(NSString *);
extern void *NCLRCurrentFramework(void);
// Keep the allocator paired with each synchronous Rust request, even
// if the player changes the active version on the main thread.
static _Thread_local void *serviceEngine;
static _Thread_local BOOL servicePinned;
static _Thread_local void *resultEngine;
static void *CommunitySymbol(const char *name, void *base) {
    void *engine = servicePinned ? serviceEngine : NCLRCurrentFramework();
    if (!strcmp(name, "nclr_community_free")) engine = resultEngine;
    else resultEngine = engine;
    return engine ? dlsym(engine, name) : base;
}

typedef struct NCLRCommunityCore NCLRCommunityCore;
extern NCLRCommunityCore *nclr_community_open(const char *settings, char **error);
#define nclr_community_open (*(__typeof__(&nclr_community_open))CommunitySymbol("nclr_community_open", (void *)&nclr_community_open))
extern char *nclr_community_call(NCLRCommunityCore *core, const char *request);
#define nclr_community_call (*(__typeof__(&nclr_community_call))CommunitySymbol("nclr_community_call", (void *)&nclr_community_call))
extern char *nclr_community_link(const char *url);
#define nclr_community_link (*(__typeof__(&nclr_community_link))CommunitySymbol("nclr_community_link", (void *)&nclr_community_link))
extern bool nclr_community_asset_redirect(const char *start, const char *target);
#define nclr_community_asset_redirect (*(__typeof__(&nclr_community_asset_redirect))CommunitySymbol("nclr_community_asset_redirect", (void *)&nclr_community_asset_redirect))
extern char *nclr_community_validate_archive(const char *path);
#define nclr_community_validate_archive (*(__typeof__(&nclr_community_validate_archive))CommunitySymbol("nclr_community_validate_archive", (void *)&nclr_community_validate_archive))
extern void nclr_community_free(char *result);
#define nclr_community_free (*(__typeof__(&nclr_community_free))CommunitySymbol("nclr_community_free", (void *)&nclr_community_free))
extern char *horizon_ios_local_mod_info(const char *path);
#define horizon_ios_local_mod_info (*(__typeof__(&horizon_ios_local_mod_info))CommunitySymbol("horizon_ios_local_mod_info", (void *)&horizon_ios_local_mod_info))
extern char *horizon_ios_mod_target_versions(void);
#define horizon_ios_mod_target_versions (*(__typeof__(&horizon_ios_mod_target_versions))CommunitySymbol("horizon_ios_mod_target_versions", (void *)&horizon_ios_mod_target_versions))

typedef void (^NCLRCommunityResult)(NSDictionary *, NSString *);
typedef void (^NCLRCommunityTransferResult)(NSData *, NSString *);

static NSString *CommunityString(id value) {
    return [value isKindOfClass:NSString.class] ? value : nil;
}

static NSString *CommunityJSON(NSDictionary *value) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:value options:0 error:nil];
    return data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : nil;
}

static NSDictionary *CommunityResult(char *value) {
    if (!value) return nil;
    NSData *data = [NSData dataWithBytes:value length:strlen(value)];
    nclr_community_free(value);
    return [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
}

NSDictionary *NCLRCommunityLink(NSURL *url) {
    return CommunityResult(nclr_community_link(url.absoluteString.UTF8String));
}

@interface NCLRCommunityTransfer : NSObject <NSURLSessionDataDelegate>
@property (nonatomic, strong) NSURLSession *session;
@property (nonatomic, copy) NSString *original;
@property (nonatomic, strong) NSFileHandle *sink;
@property (nonatomic, strong) NSMutableData *body;
@property (nonatomic, assign) NSUInteger cap;
@property (nonatomic, assign) NSUInteger count;
@property (nonatomic, assign) NSUInteger redirects;
@property (nonatomic, assign) BOOL exact;
@property (nonatomic, copy) NSString *failure;
@property (nonatomic, copy) NCLRCommunityTransferResult completion;
+ (void)load:(NSString *)address limit:(NSUInteger)size exact:(BOOL)exact
        into:(NSURL *)file timeout:(NSTimeInterval)timeout completion:(NCLRCommunityTransferResult)completion;
@end

@implementation NCLRCommunityTransfer
+ (void)load:(NSString *)address limit:(NSUInteger)size exact:(BOOL)exact
        into:(NSURL *)file timeout:(NSTimeInterval)timeout completion:(NCLRCommunityTransferResult)completion {
    NSURL *url = [NSURL URLWithString:address ?: @""];
    if (![url.scheme isEqualToString:@"https"] || !url.host.length || !size) {
        completion(nil, @"下载地址或文件大小无效。");
        return;
    }
    NCLRCommunityTransfer *transfer = [self new];
    transfer.original = address;
    transfer.cap = size;
    transfer.exact = exact;
    transfer.completion = completion;
    if (file) {
        NSError *error = nil;
        NSFileManager *files = NSFileManager.defaultManager;
        if (![files createFileAtPath:file.path contents:nil attributes:@{NSFilePosixPermissions: @0600}] ||
            !(transfer.sink = [NSFileHandle fileHandleForWritingToURL:file error:&error])) {
            completion(nil, error.localizedDescription ?: @"无法建立私有下载文件。");
            return;
        }
    } else {
        transfer.body = [NSMutableData data];
    }
    NSURLSessionConfiguration *config = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    config.requestCachePolicy = NSURLRequestReloadIgnoringLocalCacheData;
    config.HTTPShouldSetCookies = NO;
    config.HTTPCookieStorage = nil;
    config.URLCredentialStorage = nil;
    config.URLCache = nil;
    config.timeoutIntervalForRequest = MIN(15, timeout);
    config.timeoutIntervalForResource = timeout;
    NSMutableURLRequest *request = [NSMutableURLRequest
        requestWithURL:url cachePolicy:config.requestCachePolicy timeoutInterval:MIN(15, timeout)];
    if (!exact && !file) [request setValue:@"no-cache" forHTTPHeaderField:@"Cache-Control"];
    [request setValue:@"identity" forHTTPHeaderField:@"Accept-Encoding"];
    NSString *version = NSBundle.mainBundle.infoDictionary[@"CFBundleShortVersionString"] ?: @"1.0";
    [request setValue:[NSString stringWithFormat:@"NCLR/%@ (https://nclauncher.top; iOS native)", version]
       forHTTPHeaderField:@"User-Agent"];
    NSOperationQueue *delegateQueue = [NSOperationQueue new];
    delegateQueue.maxConcurrentOperationCount = 1;
    transfer.session = [NSURLSession sessionWithConfiguration:config delegate:transfer delegateQueue:delegateQueue];
    [[transfer.session dataTaskWithRequest:request] resume];
}

- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task
    willPerformHTTPRedirection:(NSHTTPURLResponse *)response newRequest:(NSURLRequest *)request
    completionHandler:(void (^)(NSURLRequest *))completionHandler {
    BOOL allowed = self.sink && ++self.redirects <= 3 &&
        nclr_community_asset_redirect(self.original.UTF8String, request.URL.absoluteString.UTF8String);
    if (!allowed) self.failure = @"服务器重定向超出了允许的下载范围。";
    completionHandler(allowed ? request : nil);
}

- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task
    didReceiveResponse:(NSURLResponse *)response
    completionHandler:(void (^)(NSURLSessionResponseDisposition))completionHandler {
    NSHTTPURLResponse *http = [response isKindOfClass:NSHTTPURLResponse.class] ? (id)response : nil;
    if (http.statusCode != 200) {
        if (!self.failure) self.failure = [NSString stringWithFormat:@"服务器响应 HTTP %ld。", (long)http.statusCode];
    } else if (response.expectedContentLength >= 0 &&
        ((uint64_t)response.expectedContentLength > self.cap ||
         (self.exact && (uint64_t)response.expectedContentLength != self.cap))) {
        self.failure = @"响应大小与注册中心记录不一致。";
    }
    completionHandler(self.failure ? NSURLSessionResponseCancel : NSURLSessionResponseAllow);
}

- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task didReceiveData:(NSData *)data {
    if (self.failure) return;
    if (data.length > self.cap - self.count) {
        self.failure = @"下载内容超过允许的大小。";
    } else {
        self.count += data.length;
        if (self.sink) {
            NSError *error = nil;
            if (![self.sink writeData:data error:&error]) self.failure = error.localizedDescription ?: @"无法写入下载文件。";
        } else {
            [self.body appendData:data];
        }
    }
    if (self.failure) [task cancel];
}

- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task didCompleteWithError:(NSError *)error {
    NSError *closeError = nil;
    [self.sink closeAndReturnError:&closeError];
    NSString *failure = self.failure ?: error.localizedDescription ?: closeError.localizedDescription;
    if (!failure && self.exact && self.count != self.cap) failure = @"下载未达到记录的文件大小。";
    self.completion(failure ? nil : self.body, failure);
    [session finishTasksAndInvalidate];
}
@end

@interface NCLRCommunityService : NSObject
@property (nonatomic, strong) dispatch_queue_t worker;
@property (nonatomic, copy) NSString *home;
@property (nonatomic, copy) NSString *platform;
@property (nonatomic, strong) NSURL *support;
@property (nonatomic, assign) NCLRCommunityCore *core;
@property (nonatomic, strong) NSMutableArray<NCLRCommunityResult> *refreshWaiters;
@property (nonatomic, assign) BOOL installing;
+ (instancetype)forHome:(NSString *)home;
- (void)send:(NSDictionary *)request completion:(NCLRCommunityResult)completion;
- (void)refresh:(NCLRCommunityResult)completion;
- (void)installStaged:(NSDictionary *)request willInstall:(dispatch_block_t)willInstall
           completion:(NCLRCommunityResult)completion;
- (void)install:(NSDictionary *)selection completion:(NCLRCommunityResult)completion;
@end

@implementation NCLRCommunityService {
    void *_coreEngine; // NULL also identifies a valid owner (linked host).
}
+ (instancetype)forHome:(NSString *)home {
    static NSMutableDictionary *services;
    @synchronized (self) {
        if (!services) services = [NSMutableDictionary dictionary];
        NCLRCommunityService *service = services[home];
        if (!service) {
            service = [self new];
            service.home = home;
            service.platform = UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPad ? @"ipados" : @"ios";
            service.worker = dispatch_queue_create("dev.zrxmaxlnx.nclr.mods", DISPATCH_QUEUE_SERIAL);
            services[home] = service;
        }
        return service;
    }
}

- (NSDictionary *)invoke:(NSDictionary *)request {
    void *engine = self.core ? _coreEngine : NCLRFrameworkForHome(self.home);
    if (!engine && [self.home.stringByDeletingLastPathComponent.stringByDeletingLastPathComponent.lastPathComponent isEqual:@"NCLR-26.4.1"])
        return @{@"error": @"对应的游戏引擎不可用"};
    if (!self.core) _coreEngine = engine;
    serviceEngine = engine;
    servicePinned = YES;
    @try {
        return [self invokePinned:request];
    } @finally {
        servicePinned = NO;
        serviceEngine = NULL;
    }
}

- (NSDictionary *)invokePinned:(NSDictionary *)request {
    if (!self.core) {
        NSDictionary *bundle = NSBundle.mainBundle.infoDictionary;
        NSString *key = CommunityString(bundle[@"NCLRCommunityRegistryPublicKey"]);
        if (!key.length) return @{@"error": @"此构建尚未配置注册中心公钥。"};
        NSURL *directory = [NSFileManager.defaultManager URLsForDirectory:NSApplicationSupportDirectory
                                                               inDomains:NSUserDomainMask].firstObject;
        if (!directory) return @{@"error": @"无法访问应用的私有存储。"};
        self.support = [directory URLByAppendingPathComponent:([self.home.stringByDeletingLastPathComponent.stringByDeletingLastPathComponent.lastPathComponent isEqual:@"NCLR-26.4.1"] ? @"nclr-mod-community-26.4.1" : @"nclr-mod-community") isDirectory:YES];
        BOOL hasWasmStandardLibrary =
            [NSBundle.mainBundle URLForResource:@"horizon-wasm-std" withExtension:@"wasm"] != nil ||
            [NSFileManager.defaultManager fileExistsAtPath:[NSBundle.mainBundle.bundlePath
                stringByAppendingPathComponent:@"horizon-wasm-std/manifest.json"]];
        NSMutableDictionary *config = [@{
            @"publicKey": key, @"support": self.support.path, @"gameHome": self.home,
            @"platform": self.platform,
            @"nclrVersion": CommunityString(bundle[@"CFBundleShortVersionString"]) ?: @"",
            @"wasmStandardLibrary": [NSNumber numberWithBool:hasWasmStandardLibrary],
        } mutableCopy];
        NSString *root = CommunityString(bundle[@"NCLRCommunityRegistryRootURL"]);
        if (root.length) config[@"rootUrl"] = root;
        id minimum = bundle[@"NCLRCommunityMinimumRevision"];
        if (minimum) config[@"minimumRevision"] = minimum;
        char *failure = NULL;
        self.core = nclr_community_open(CommunityJSON(config).UTF8String, &failure);
        if (!self.core) return CommunityResult(failure) ?: @{@"error": @"注册中心初始化失败。"};
        NSURL *staging = [self.support URLByAppendingPathComponent:@"staging" isDirectory:YES];
        for (NSURL *item in [NSFileManager.defaultManager contentsOfDirectoryAtURL:staging
                    includingPropertiesForKeys:@[] options:NSDirectoryEnumerationSkipsHiddenFiles error:nil]) {
            if ([item.pathExtension isEqualToString:@"part"]) [NSFileManager.defaultManager removeItemAtURL:item error:nil];
        }
    }
    return CommunityResult(nclr_community_call(self.core, CommunityJSON(request).UTF8String))
        ?: @{@"error": @"注册中心客户端返回了无法读取的结果。"};
}

- (void)send:(NSDictionary *)request completion:(NCLRCommunityResult)completion {
    dispatch_async(self.worker, ^{
        NSDictionary *response = [self invoke:request];
        dispatch_async(dispatch_get_main_queue(), ^{ completion(response[@"value"], response[@"error"]); });
    });
}

- (void)get:(NSString *)url size:(NSUInteger)size exact:(BOOL)exact into:(NSURL *)file
    timeout:(NSTimeInterval)timeout completion:(NCLRCommunityTransferResult)completion {
    [NCLRCommunityTransfer load:url limit:size exact:exact into:file timeout:timeout completion:^(NSData *body, NSString *error) {
        dispatch_async(self.worker, ^{ completion(body, error); });
    }];
}

- (void)getText:(NSString *)url size:(NSUInteger)size exact:(BOOL)exact
     completion:(void (^)(NSString *, NSString *))completion {
    [self get:url size:size exact:exact into:nil timeout:25 completion:^(NSData *data, NSString *error) {
        NSString *body = data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : nil;
        completion(body, error ?: (body ? nil : @"注册中心响应不是有效的 UTF-8 文本。"));
    }];
}

- (void)finishRefresh:(NSDictionary *)response {
    NSArray<NCLRCommunityResult> *waiters = self.refreshWaiters;
    self.refreshWaiters = nil;
    for (NCLRCommunityResult waiter in waiters) waiter(response[@"value"], response[@"error"]);
}

- (void)refreshOnWorker:(NCLRCommunityResult)completion {
    if (self.refreshWaiters) {
        [self.refreshWaiters addObject:[completion copy]];
        return;
    }
    self.refreshWaiters = [NSMutableArray arrayWithObject:[completion copy]];
    NSDictionary *root = [self invoke:@{@"op": @"root"}];
    if (root[@"error"]) { [self finishRefresh:root]; return; }
    [self getText:root[@"value"][@"url"] size:[root[@"value"][@"limit"] unsignedIntegerValue] exact:NO
       completion:^(NSString *envelope, NSString *error) {
        if (error) { [self finishRefresh:@{@"error": error}]; return; }
        NSDictionary *targets = [self invoke:@{@"op": @"targets", @"envelope": envelope}];
        if (targets[@"error"]) { [self finishRefresh:targets]; return; }
        if ([targets[@"value"][@"unchanged"] boolValue]) { [self finishRefresh:targets]; return; }
        NSDictionary *catalog = targets[@"value"][@"catalog"];
        NSDictionary *revocations = targets[@"value"][@"revocations"];
        dispatch_group_t artifacts = dispatch_group_create();
        __block NSString *catalogBody;
        __block NSString *revocationsBody;
        __block NSString *failure;
        dispatch_group_enter(artifacts);
        [self getText:catalog[@"url"] size:[catalog[@"size"] unsignedIntegerValue] exact:YES
           completion:^(NSString *body, NSString *error) {
            catalogBody = body;
            failure = failure ?: error;
            dispatch_group_leave(artifacts);
        }];
        dispatch_group_enter(artifacts);
        [self getText:revocations[@"url"] size:[revocations[@"size"] unsignedIntegerValue] exact:YES
           completion:^(NSString *body, NSString *error) {
            revocationsBody = body;
            failure = failure ?: error;
            dispatch_group_leave(artifacts);
        }];
        dispatch_group_notify(artifacts, self.worker, ^{
            [self finishRefresh:failure ? @{@"error": failure} : [self invoke:@{
                @"op": @"accept", @"envelope": envelope, @"catalog": catalogBody, @"revocations": revocationsBody,
            }]];
        });
    }];
}

- (void)refresh:(NCLRCommunityResult)completion {
    dispatch_async(self.worker, ^{
        [self refreshOnWorker:^(NSDictionary *value, NSString *error) {
            NSString *failure = error ?: [self invoke:@{@"op": @"inventory"}][@"error"];
            dispatch_async(dispatch_get_main_queue(), ^{ completion(failure ? nil : value, failure); });
        }];
    });
}

- (void)installStaged:(NSDictionary *)request willInstall:(dispatch_block_t)willInstall
           completion:(NCLRCommunityResult)completion {
    dispatch_async(self.worker, ^{
        [self refreshOnWorker:^(NSDictionary *unused, NSString *error) {
            if (!error) dispatch_async(dispatch_get_main_queue(), willInstall);
            NSDictionary *result = error ? @{@"error": error} : [self invoke:request];
            dispatch_async(dispatch_get_main_queue(), ^{ completion(result[@"value"], result[@"error"]); });
        }];
    });
}

- (NSDictionary *)request:(NSString *)op selection:(NSDictionary *)selection staging:(NSURL *)stage {
    NSMutableDictionary *request = [selection mutableCopy];
    request[@"op"] = op;
    if (stage) request[@"staging"] = stage.path;
    return request;
}

- (void)downloadFrom:(NSArray<NSString *> *)urls index:(NSUInteger)index size:(NSUInteger)size
           selection:(NSDictionary *)selection deadline:(NSTimeInterval)deadline
           lastError:(NSString *)lastError completion:(NCLRCommunityResult)completion {
    NSTimeInterval remaining = deadline - NSProcessInfo.processInfo.systemUptime;
    if (index >= urls.count || remaining <= 0) {
        completion(nil, lastError ?: @"当前没有可用的受信任下载源。");
        return;
    }
    NSURL *staging = [self.support URLByAppendingPathComponent:@"staging" isDirectory:YES];
    NSURL *file = [staging URLByAppendingPathComponent:[NSUUID.UUID.UUIDString stringByAppendingPathExtension:@"part"]];
    [self get:urls[index] size:size exact:YES into:file timeout:MIN(45, remaining) completion:^(NSData *unused, NSString *transportError) {
        NSString *failure = transportError;
        if (!failure) failure = [self invoke:[self request:@"verifyDownload" selection:selection staging:file]][@"error"];
        if (failure) {
            [NSFileManager.defaultManager removeItemAtURL:file error:nil];
            [self downloadFrom:urls index:index + 1 size:size selection:selection deadline:deadline
                      lastError:failure completion:completion];
            return;
        }
        // Start a new root check immediately before promoting the staged file.
        [self refreshOnWorker:^(NSDictionary *unused, NSString *error) {
            NSDictionary *installed = error ? @{@"error": error} :
                [self invoke:[self request:@"install" selection:selection staging:file]];
            [NSFileManager.defaultManager removeItemAtURL:file error:nil];
            completion(installed[@"value"], installed[@"error"]);
        }];
    }];
}

- (void)install:(NSDictionary *)selection completion:(NCLRCommunityResult)completion {
    dispatch_async(self.worker, ^{
        if (self.installing) {
            dispatch_async(dispatch_get_main_queue(), ^{ completion(nil, @"另一项模组安装正在进行。"); });
            return;
        }
        self.installing = YES;
        NCLRCommunityResult finish = ^(NSDictionary *value, NSString *error) {
            self.installing = NO;
            dispatch_async(dispatch_get_main_queue(), ^{ completion(value, error); });
        };
        [self refreshOnWorker:^(NSDictionary *unused, NSString *error) {
            NSString *failure = error ?: [self invoke:@{@"op": @"inventory"}][@"error"];
            if (failure) { finish(nil, failure); return; }
            NSDictionary *plan = [self invoke:[self request:@"plan" selection:selection staging:nil]];
            if (plan[@"error"]) { finish(nil, plan[@"error"]); return; }
            [self downloadFrom:plan[@"value"][@"urls"] index:0 size:[plan[@"value"][@"size"] unsignedIntegerValue]
                     selection:selection deadline:NSProcessInfo.processInfo.systemUptime + 100
                     lastError:nil completion:finish];
        }];
    });
}
@end

void NCLRCommunityCoreRequest(NSString *home, NSDictionary *request,
                              NCLRCommunityCompletion completion) {
    if (!completion) return;
    [[NCLRCommunityService forHome:home] send:request ?: @{} completion:completion];
}

void NCLRCommunityRefreshCatalog(NSString *home, NCLRCommunityCompletion completion) {
    if (!completion) return;
    [[NCLRCommunityService forHome:home] refresh:completion];
}

void NCLRCommunityInstallStaged(NSString *home, NSDictionary *request,
                                dispatch_block_t willInstall, NCLRCommunityCompletion completion) {
    if (!completion) return;
    NSMutableDictionary *install = [request mutableCopy];
    install[@"op"] = @"install";
    [[NCLRCommunityService forHome:home] installStaged:install willInstall:willInstall completion:completion];
}

NSDictionary *NCLRLocalModInfo(NSString *path) {
    return CommunityResult(horizon_ios_local_mod_info(path.fileSystemRepresentation));
}

NSDictionary *NCLRModTargetVersions(void) {
    return CommunityResult(horizon_ios_mod_target_versions()) ?: @{};
}

BOOL NCLRCommunityValidateResourceArchive(NSString *path, NSString **error) {
    if (path.length == 0) {
        if (error) *error = @"Resource archive path is empty.";
        return NO;
    }
    NSDictionary *result = CommunityResult(nclr_community_validate_archive(path.UTF8String));
    NSString *failure = CommunityString(result[@"error"]);
    if (failure) {
        if (error) *error = failure;
        return NO;
    }
    if (!result[@"value"]) {
        if (error) *error = @"Resource archive validation failed.";
        return NO;
    }
    return YES;
}

void NCLRCommunityRevocations(NSString *home, void (^completion)(NSArray<NSDictionary *> *)) {
    NCLRCommunityService *service = [NCLRCommunityService forHome:home];
    NCLRCommunityResult showWarnings = ^(NSDictionary *value, NSString *error) {
        if (value) completion(value[@"items"] ?: @[]);
    };
    [service send:@{@"op": @"inventory"} completion:^(NSDictionary *unused, NSString *inventoryError) {
        if (inventoryError) return;
        [service send:@{@"op": @"warnings"} completion:showWarnings];
        [service refresh:^(NSDictionary *unused, NSString *error) {
            if (!error) [service send:@{@"op": @"warnings"} completion:showWarnings];
        }];
    }];
}

static UITableViewCell *CommunityCell(NSString *title, NSString *detail, BOOL actionable) {
    UITableViewCell *cell = [[UITableViewCell alloc] initWithStyle:UITableViewCellStyleDefault reuseIdentifier:nil];
    UIListContentConfiguration *content = [UIListContentConfiguration subtitleCellConfiguration];
    content.text = title;
    content.secondaryText = detail;
    content.textProperties.numberOfLines = 0;
    content.secondaryTextProperties.numberOfLines = 0;
    cell.contentConfiguration = content;
    cell.accessoryType = actionable ? UITableViewCellAccessoryDisclosureIndicator : UITableViewCellAccessoryNone;
    cell.selectionStyle = actionable ? UITableViewCellSelectionStyleDefault : UITableViewCellSelectionStyleNone;
    return cell;
}

@interface NCLRCommunityProject : UITableViewController
@property (nonatomic, strong) NSDictionary *project;
@property (nonatomic, copy) NSString *requestedVersion;
@property (nonatomic, strong) NCLRCommunityService *service;
@property (nonatomic, copy) dispatch_block_t onChange;
@property (nonatomic, assign) BOOL installing;
@property (nonatomic, copy) NSString *status;
@end

@implementation NCLRCommunityProject
- (BOOL)prefersHomeIndicatorAutoHidden { return YES; }
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures { return UIRectEdgeBottom; }
- (void)viewDidLoad {
    [super viewDidLoad];
    self.title = self.project[@"name"];
    self.tableView.rowHeight = UITableViewAutomaticDimension;
    self.tableView.estimatedRowHeight = 58;
}

- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    NSString *requested = self.requestedVersion;
    self.requestedVersion = nil;
    if (!requested.length) return;
    NSArray *versions = self.project[@"versions"];
    NSUInteger row = [versions indexOfObjectPassingTest:^BOOL(NSDictionary *version, NSUInteger i, BOOL *stop) {
        return [version[@"version"] isEqual:requested];
    }];
    if (row != NSNotFound) {
        [self.tableView scrollToRowAtIndexPath:[NSIndexPath indexPathForRow:row inSection:1]
                            atScrollPosition:UITableViewScrollPositionTop animated:NO];
    } else {
        self.status = [NSString stringWithFormat:@"注册中心没有版本 %@。", requested];
        [self.tableView reloadSections:[NSIndexSet indexSetWithIndex:0] withRowAnimation:UITableViewRowAnimationNone];
    }
}

- (NSInteger)numberOfSectionsInTableView:(UITableView *)tableView { return 2; }

- (NSInteger)tableView:(UITableView *)tableView numberOfRowsInSection:(NSInteger)section {
    return section == 0 ? 1 : [self.project[@"versions"] count];
}

- (NSString *)tableView:(UITableView *)tableView titleForHeaderInSection:(NSInteger)section {
    return section == 0 ? @"项目" : @"版本";
}

- (BOOL)canInstall:(NSDictionary *)version {
    return !self.installing && [version[@"available"] boolValue] && [version[@"supportedDevice"] boolValue] &&
        ![version[@"version"] isEqual:CommunityString(self.project[@"installed"])];
}

- (UITableViewCell *)tableView:(UITableView *)tableView cellForRowAtIndexPath:(NSIndexPath *)row {
    if (row.section == 0) {
        NSMutableArray *lines = [NSMutableArray arrayWithObject:self.project[@"summary"]];
        NSArray *authors = self.project[@"authors"];
        if (authors.count) [lines addObject:[authors componentsJoinedByString:@"、"]];
        if ([self.project[@"license"] length]) [lines addObject:self.project[@"license"]];
        NSString *installed = CommunityString(self.project[@"installed"]);
        if (installed.length) [lines addObject:[@"已安装 " stringByAppendingString:installed]];
        NSString *description = CommunityString(self.project[@"description"]);
        if (description.length) [lines addObject:description];
        if (self.status.length) [lines addObject:self.status];
        return CommunityCell(self.project[@"name"], [lines componentsJoinedByString:@"\n\n"], NO);
    }
    NSDictionary *version = self.project[@"versions"][row.row];
    NSString *number = version[@"version"];
    NSString *size = [NSByteCountFormatter stringFromByteCount:[version[@"size"] longLongValue]
                                                   countStyle:NSByteCountFormatterCountStyleFile];
    NSString *state = nil;
    NSString *revocation = CommunityString(version[@"revocation"]);
    if (![version[@"available"] boolValue]) state = revocation ? [@"已撤销 · " stringByAppendingString:revocation] : @"已下架";
    else if (![version[@"supportedDevice"] boolValue]) state = @"此设备无法安装";
    else if ([number isEqual:CommunityString(self.project[@"installed"])]) state = @"已安装";
    else state = @"可安装";
    NSString *requirements = [NSString stringWithFormat:@"Minecraft %@ · API %@ · %@",
        [version[@"gameVersions"] componentsJoinedByString:@", "], version[@"apiVersion"],
        [version[@"platforms"] componentsJoinedByString:@", "]];
    NSMutableArray *detail = [NSMutableArray arrayWithArray:@[
        [NSString stringWithFormat:@"%@ · %@ · %@", version[@"channel"], size, state],
        requirements, version[@"publishedAt"],
    ]];
    if ([version[@"versionMismatch"] boolValue]) [detail addObject:@"版本不一致，可能不兼容"];
    if ([version[@"changelog"] length]) [detail addObject:version[@"changelog"]];
    return CommunityCell(number, [detail componentsJoinedByString:@"\n"], [self canInstall:version]);
}

- (void)tableView:(UITableView *)tableView didSelectRowAtIndexPath:(NSIndexPath *)row {
    [tableView deselectRowAtIndexPath:row animated:YES];
    if (row.section != 1) return;
    NSDictionary *version = self.project[@"versions"][row.row];
    if (![self canInstall:version]) return;
    NSString *installed = CommunityString(self.project[@"installed"]);
    NSString *size = [NSByteCountFormatter stringFromByteCount:[version[@"size"] longLongValue]
                                                   countStyle:NSByteCountFormatterCountStyleFile];
    NSString *capabilities = [version[@"capabilities"] componentsJoinedByString:@", "];
    NSString *message = [NSString stringWithFormat:
        @"%@ · %@\n能力声明 %@\nSHA-256\n%@\n\n%@",
        version[@"version"], size, capabilities.length ? capabilities : @"无", version[@"sha256"],
        installed.length ? @"现有版本仅在匹配已签名文件时才会替换。"
                         : @"安装后可在模组页启用。"];
    UIAlertController *confirm = [UIAlertController alertControllerWithTitle:self.project[@"name"]
        message:message preferredStyle:UIAlertControllerStyleAlert];
    [confirm addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    [confirm addAction:[UIAlertAction actionWithTitle:installed ? @"下载并替换" : @"下载并安装"
        style:UIAlertActionStyleDefault handler:^(__unused UIAlertAction *action) {
            [self installVersion:version installed:installed];
        }]];
    [self presentViewController:confirm animated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
}

- (void)installVersion:(NSDictionary *)version installed:(NSString *)installed {
    self.installing = YES;
    self.navigationController.modalInPresentation = YES;
    self.navigationItem.hidesBackButton = YES;
    self.navigationController.interactivePopGestureRecognizer.enabled = NO;
    self.status = @"正在下载并校验模组…";
    self.navigationItem.prompt = self.status;
    [self.tableView reloadData];
    [self.service install:@{
        @"id": self.project[@"id"], @"version": version[@"version"], @"sha256": version[@"sha256"],
        @"installed": installed ?: (id)NSNull.null,
    } completion:^(NSDictionary *value, NSString *error) {
        self.installing = NO;
        self.navigationController.modalInPresentation = NO;
        self.navigationItem.hidesBackButton = NO;
        self.navigationController.interactivePopGestureRecognizer.enabled = YES;
        self.navigationItem.prompt = nil;
        if (error) {
            self.status = [@"安装失败 · " stringByAppendingString:error];
            [self.tableView reloadData];
            UIAlertController *failed = [UIAlertController alertControllerWithTitle:@"安装失败"
                message:error preferredStyle:UIAlertControllerStyleAlert];
            [failed addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
            if (self.view.window) [self presentViewController:failed animated:YES completion:nil];
            return;
        }
        self.status = [value[@"enabled"] boolValue] ? @"安装完成，模组已启用。" : @"安装完成。可在模组页启用。";
        [self.service send:@{@"op": @"project", @"id": self.project[@"id"]} completion:^(NSDictionary *project, NSString *unused) {
            if (project) self.project = project;
            [self.tableView reloadData];
            UIAccessibilityPostNotification(UIAccessibilityAnnouncementNotification, self.status);
        }];
        if (self.onChange) self.onChange();
    }];
}
@end

@interface NCLRCommunityBrowser : UITableViewController <UISearchResultsUpdating>
@property (nonatomic, strong) NCLRCommunityService *service;
@property (nonatomic, strong) NSDictionary *route;
@property (nonatomic, copy) dispatch_block_t onChange;
@property (nonatomic, strong) NSDictionary *catalog;
@property (nonatomic, strong) NSArray<NSDictionary *> *items;
@property (nonatomic, copy) NSString *category;
@property (nonatomic, copy) NSString *status;
@property (nonatomic, assign) BOOL updating;
@property (nonatomic, assign) NSUInteger page;
@property (nonatomic, assign) NSUInteger querySerial;
@end

@implementation NCLRCommunityBrowser
- (BOOL)prefersHomeIndicatorAutoHidden { return YES; }
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures { return UIRectEdgeBottom; }
- (void)viewDidLoad {
    [super viewDidLoad];
    self.title = @"模组社区";
    self.tableView.rowHeight = UITableViewAutomaticDimension;
    self.tableView.estimatedRowHeight = 56;
    self.definesPresentationContext = YES;
    UISearchController *search = [[UISearchController alloc] initWithSearchResultsController:nil];
    search.searchResultsUpdater = self;
    search.obscuresBackgroundDuringPresentation = NO;
    search.searchBar.placeholder = @"搜索名称、作者或标签";
    self.navigationItem.searchController = search;
    self.navigationItem.hidesSearchBarWhenScrolling = NO;
    self.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc]
        initWithBarButtonSystemItem:UIBarButtonSystemItemDone target:self action:@selector(close)];
    self.refreshControl = [UIRefreshControl new];
    [self.refreshControl addTarget:self action:@selector(refreshRegistry) forControlEvents:UIControlEventValueChanged];
    [self updateFilterMenu];
    [self refreshRegistry];
}

- (void)viewWillAppear:(BOOL)animated {
    [super viewWillAppear:animated];
    if (!self.updating) [self loadPage:0];
}

- (void)close {
    [self dismissViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
}

- (void)updateFilterMenu {
    __weak typeof(self) weakSelf = self;
    UIAction *all = [UIAction actionWithTitle:@"全部分类" image:nil identifier:nil handler:^(__unused UIAction *action) {
        weakSelf.category = nil;
        [weakSelf loadPage:0];
    }];
    all.state = self.category ? UIMenuElementStateOff : UIMenuElementStateOn;
    NSMutableArray<UIMenuElement *> *categories = [NSMutableArray arrayWithObject:all];
    for (NSDictionary *category in self.catalog[@"categories"]) {
        NSString *idValue = category[@"id"];
        NSString *name = CommunityString(category[@"nameZh"]) ?: category[@"name"];
        UIAction *filter = [UIAction actionWithTitle:name image:nil identifier:nil handler:^(__unused UIAction *action) {
            weakSelf.category = idValue;
            [weakSelf loadPage:0];
        }];
        filter.state = [idValue isEqual:self.category] ? UIMenuElementStateOn : UIMenuElementStateOff;
        [categories addObject:filter];
    }
    UIAction *refresh = [UIAction actionWithTitle:@"刷新注册中心" image:nil identifier:nil handler:^(__unused UIAction *action) {
        [weakSelf refreshRegistry];
    }];
    UIMenu *menu = [UIMenu menuWithTitle:@"模组社区" children:@[
        [UIMenu menuWithTitle:@"分类" children:categories], refresh,
    ]];
    self.navigationItem.rightBarButtonItem = [[UIBarButtonItem alloc] initWithTitle:@"筛选" menu:menu];
}

- (void)refreshRegistry {
    if (self.updating) return;
    self.updating = YES;
    self.status = @"正在校验注册中心…";
    [self loadPage:0];
    [self.service refresh:^(NSDictionary *unused, NSString *error) {
        self.updating = NO;
        [self.refreshControl endRefreshing];
        self.status = error;
        [self loadPage:0];
        [self openPendingRoute];
    }];
}

- (void)updateSearchResultsForSearchController:(UISearchController *)controller { [self loadPage:0]; }

- (void)loadPage:(NSUInteger)page {
    NSUInteger serial = ++self.querySerial;
    [self.service send:@{
        @"op": @"view", @"query": self.navigationItem.searchController.searchBar.text ?: @"",
        @"category": self.category ?: (id)NSNull.null, @"compatibleOnly": @NO, @"page": @(page),
    } completion:^(NSDictionary *value, NSString *error) {
        if (serial != self.querySerial) return;
        self.catalog = value;
        if (error && !self.updating) self.status = error;
        NSArray *results = value[@"projects"] ?: @[];
        self.items = page ? [self.items arrayByAddingObjectsFromArray:results] : results;
        self.page = page;
        [self updateFilterMenu];
        [self.tableView reloadData];
    }];
}

- (void)openPendingRoute {
    if (!self.route || self.updating) return;
    NSDictionary *route = self.route;
    self.route = nil;
    [self openProject:route[@"id"] version:CommunityString(route[@"version"])];
}

- (void)openProject:(NSString *)projectID version:(NSString *)version {
    [self.service send:@{@"op": @"project", @"id": projectID} completion:^(NSDictionary *project, NSString *error) {
        if (!self.view.window) return;
        if (error) {
            self.status = error;
            [self.tableView reloadData];
            return;
        }
        NCLRCommunityProject *detail = [[NCLRCommunityProject alloc] initWithStyle:UITableViewStyleInsetGrouped];
        detail.service = self.service;
        detail.project = project;
        detail.requestedVersion = version;
        detail.onChange = self.onChange;
        self.navigationItem.searchController.active = NO;
        [self.navigationController pushViewController:detail animated:!UIAccessibilityIsReduceMotionEnabled()];
    }];
}

- (NSInteger)numberOfSectionsInTableView:(UITableView *)tableView { return 2; }

- (NSInteger)tableView:(UITableView *)tableView numberOfRowsInSection:(NSInteger)section {
    return section == 0 ? 1 : self.items.count + ([self.catalog[@"hasMore"] boolValue] ? 1 : 0);
}

- (UITableViewCell *)tableView:(UITableView *)tableView cellForRowAtIndexPath:(NSIndexPath *)row {
    if (row.section == 0) {
        NSNumber *revision = self.catalog[@"revision"];
        NSArray *warnings = self.catalog[@"warnings"];
        NSMutableArray *lines = [NSMutableArray array];
        if (self.status.length) [lines addObject:self.status];
        if (revision) [lines addObject:[NSString stringWithFormat:@"已验证修订 %@ · Minecraft %@ · API %@",
            revision, self.catalog[@"game"], self.catalog[@"api"]]];
        if (warnings.count) [lines addObject:[NSString stringWithFormat:@"%lu 个本地模组版本已撤销。", (unsigned long)warnings.count]];
        if (!self.items.count && !self.updating && revision) [lines addObject:@"没有符合条件的项目。可以清除筛选或更改搜索词。"];
        return CommunityCell(@"NCLR Mods", [lines componentsJoinedByString:@"\n"], NO);
    }
    if (row.row == (NSInteger)self.items.count) return CommunityCell(@"加载更多", nil, YES);
    NSDictionary *project = self.items[row.row];
    NSString *installed = CommunityString(project[@"installed"]);
    NSString *update = CommunityString(project[@"update"]);
    NSString *details = project[@"summary"];
    if (installed) details = [details stringByAppendingFormat:@"\n已安装 %@%@", installed,
        update ? [NSString stringWithFormat:@" · 更新至 %@", update] : @""];
    return CommunityCell(project[@"name"], details, YES);
}

- (void)tableView:(UITableView *)tableView didSelectRowAtIndexPath:(NSIndexPath *)row {
    [tableView deselectRowAtIndexPath:row animated:YES];
    if (row.section != 1) return;
    if (row.row == (NSInteger)self.items.count) [self loadPage:self.page + 1];
    else [self openProject:self.items[row.row][@"id"] version:nil];
}
@end

@interface NCLRCommunityNavigationController : UINavigationController
@end

@implementation NCLRCommunityNavigationController
- (BOOL)prefersHomeIndicatorAutoHidden { return YES; }
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures { return UIRectEdgeBottom; }
@end

BOOL NCLRShowModCommunity(UIViewController *presenter, NSString *home, NSDictionary *route, dispatch_block_t onChange) {
    UIViewController *presented = presenter.presentedViewController;
    if ([presented isKindOfClass:UINavigationController.class]) {
        UINavigationController *navigation = (id)presented;
        UIViewController *root = navigation.viewControllers.firstObject;
        if ([root isKindOfClass:NCLRCommunityBrowser.class] && route && !navigation.modalInPresentation) {
            if (navigation.topViewController.presentedViewController) return NO;
            NCLRCommunityBrowser *browser = (id)root;
            [navigation popToRootViewControllerAnimated:NO];
            browser.route = route;
            [browser openPendingRoute];
            return YES;
        }
    }
    if (presented || presenter.view.window.hidden || !presenter.view.window) return NO;
    NCLRCommunityBrowser *browser = [[NCLRCommunityBrowser alloc] initWithStyle:UITableViewStyleInsetGrouped];
    browser.service = [NCLRCommunityService forHome:home];
    browser.onChange = onChange;
    browser.route = route;
    UINavigationController *navigation = [[NCLRCommunityNavigationController alloc] initWithRootViewController:browser];
    navigation.modalPresentationStyle = UIModalPresentationFormSheet;
    [presenter presentViewController:navigation animated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
    return YES;
}
