"""Exercise the actual Objective-C selector across cold processes with fixture dylibs."""
import os, re, subprocess, tempfile, platform
from pathlib import Path

repo = Path(__file__).resolve().parents[1]
src = (repo/'ios/main_l1.m').read_text()
def section(a,b):
    start = src.index(a)
    return src[start:src.index(b,start)]

selector = section('#import <dlfcn.h>', '#define nclr_direct_install')
selector = selector.replace('NSBundle.mainBundle.privateFrameworksPath', 'testRoot()')
documents = section('static NSString *NCLRDocuments(void) {','/// A user-visible switch')
documents = documents.replace('paths.firstObject ?: NSTemporaryDirectory()', 'testRoot()')
profile = section('static BOOL NCLRValidProfile(', 'static void NCLRFetchProfile')
instances = (
    section('static NSString *NCLRString(id value) {', 'static NSString *NCLRDocuments(void) {')
    + section('static void NCLRCreateDirectory(NSString *path) {','static NSString *NCLRReadAccountSecret')
    + section('@interface NCLRVersion : NSObject', 'extern uint32_t horizon_ios_boot_stage')
    + section('static BOOL NCLRValidInstanceFolder(', '@interface NCLRStore : NSObject')
    + """@interface NCLRStore : NSObject
@property(nonatomic, strong) NCLRVersion *selected;
@property(nonatomic, strong) NSMutableArray<NCLRVersion *> *versions;
@property(nonatomic, copy) NSString *selectedVersion;
@property(nonatomic, copy) NSString *packTrialID;
@property(nonatomic, copy) NSString *packReadyID;
- (BOOL)confirmPack:(NSString *)storageID;
@property(nonatomic, copy) NSString *packPreviousID;
- (BOOL)selectVersion:(NCLRVersion *)version;
- (BOOL)persistInstances;
- (BOOL)ownsInstanceDirectory:(NCLRVersion *)version;
- (BOOL)canBindExistingVersion:(NCLRVersion *)version;
- (BOOL)bindExistingVersion:(NCLRVersion *)version toPackHash:(NSString *)hash;
- (BOOL)prepareDirectoryForVersion:(NCLRVersion *)version;
@end
@implementation NCLRStore
"""
    + section('- (BOOL)confirmPack:(NSString *)storageID {','- (BOOL)rollbackPack {')
    + section('- (NSString *)versionsDirectory {','- (NSString *)configPath {')
    + section('- (BOOL)prepareDirectoryForVersion:(NCLRVersion *)version {','- (BOOL)prepareRuntimeLinks {')
    + """
- (BOOL)persistInstances { return getenv("TEST_PERSIST_FAIL") == NULL; }
- (BOOL)selectVersion:(NCLRVersion *)version {
    if (![self.versions containsObject:version]) return NO;
    NSString *old = self.selectedVersion;
    self.selectedVersion = version.identifier;
    if (![self persistInstances]) { self.selectedVersion = old; return NO; }
    return YES;
}
@end
"""
)
symbols = re.findall(r'^            "(\w+)",$', selector, re.M)
assert len(symbols)==51

# Exercise the exact directory expression used by the community service.
# Both games may have the same non-null host, even for a background job.
community = (repo/'ios/NCLRModCommunity.m').read_text()
support = re.search(r'self.support = .*URLByAppendingPathComponent:(.+) isDirectory:YES', community)[1]
assert 'serviceEngine' not in support and 'self.home' in support
assert support in (repo/'horizon-26.4.1/launcher-dual.patch').read_text()
download = (repo/'ios/NCLRDownloadCenter.swift').read_text()
for directory in ('nclr-mod-community', 'nclr-mod-community-26.4.1'):
    assert f'"{directory}/staging"' in download and f'@"{directory}"' in support
scope_driver = 'static NSString *supportForHome(NSString *home) { return ' + support.replace('self.home', 'home') + '; }\n'

# Preprocess both production branches even on hosts without UIKit. Headers
# are intentionally excluded. This checks routing, not Apple SDK compilation.
plain = re.sub(r"^#(?:import|include) .*", "", src, flags=re.M)
for mode in (0, 1):
    output = subprocess.check_output(["gcc" if os.name == "nt" else "cc", "-E", "-P", "-x", "c",
                                      f"-DNCLR_SINGLE_CORE={mode}", "-"], input=plain.encode()).decode()
    if mode:
        assert "nclr_run_baseline_263" not in output
        assert "Horizon264.framework" not in output and "dlopen(" not in output
        assert "engine = RTLD_MAIN_ONLY;" in output
        assert "nclr_run_baseline_264_verified(resources.UTF8String" in output
        assert "result = horizon_ios_run(" not in output
        assert "nclr_single_launch_allowed(" in output
    else:
        assert "nclr_run_baseline_263_catalog(path, wire, metadata)" in output
        assert "Horizon264.framework" in output and "dlopen(" in output
print("PASS single and legacy launcher preprocessor routing")

with tempfile.TemporaryDirectory() as tmp:
    # Run the production frame gate even on hosts without UIKit.
    gate = section('if (self.packReady && link.timestamp', '        if (self.packReady())')
    assert 'cadence.packReady()' not in src
    harness = """
#include <assert.h>
static int stage, tasks;
static int horizon_ios_boot_stage(int reset) { (void)reset; return stage; }
static unsigned horizon_ios_menu_tasks(int reset) { (void)reset; return tasks; }
static struct { int packReady; double retryPackAt; } self;
static struct { double timestamp; } link;
static int eligible(void) {
""" + gate + """
        return 1;
    }
    return 0;
}
int main(void) {
    self.packReady = 1;
    stage = 11; tasks = 511;
    assert(!eligible());
    tasks |= 512;
    stage = 10;
    assert(!eligible());
    stage = 11;
    assert(eligible());
    self.retryPackAt = 2;
    assert(!eligible());
    link.timestamp = 2;
    assert(eligible());
    self.packReady = 0;
    assert(!eligible());
}
"""
    frame = Path(tmp)/('frame.exe' if os.name == 'nt' else 'frame')
    subprocess.run(['gcc' if os.name == 'nt' else 'cc', '-std=c11', '-Wall', '-Werror',
                    '-x', 'c', '-', '-o', str(frame)], input=harness.encode(), check=True)
    subprocess.run([str(frame)], check=True)
    print('PASS title frame required before pack confirmation and retry')
    # Run the actual owner selection and assignment with a simulated framework
    # change. A null handle is the linked host, not an uninitialized owner.
    select = re.search(r"    void \*engine = .*NCLRFrameworkForHome\(self.home\);", community)[0]
    remember = re.search(r"    if .*_coreEngine = engine;", community)[0]
    owner = Path(tmp)/('owner.exe' if os.name == 'nt' else 'owner')
    harness = r"""
#include <assert.h>
#include <stddef.h>
static void *current, *_coreEngine;
static struct { void *core; int home; } self;
static void *NCLRFrameworkForHome(int home) { (void)home; return current; }
static void *resolve(void) {
""" + select + "\n" + remember + r"""
    return engine;
}
int main(void) {
    int shared, core;
    for (int i = 0; i < 2; ++i) {
        void *first = i ? NULL : &shared;
        void *second = i ? &shared : NULL;
        self.core = NULL;
        current = second;
        assert(resolve() == second); /* open fails */
        current = first;
        assert(resolve() == first);
        self.core = &core;
        current = second;
        assert(resolve() == first);
    }
}
"""
    subprocess.run(['gcc' if os.name == 'nt' else 'cc', '-std=c11', '-Wall', '-Werror',
                    '-x', 'c', '-', '-o', str(owner)], input=harness.encode(), check=True)
    subprocess.run([str(owner)], check=True)
    print('PASS community core owner across host changes and failed opens')
    binary = Path(tmp)/('session.exe' if os.name == 'nt' else 'session')
    subprocess.run(['gcc' if os.name == 'nt' else 'cc', '-std=c11', '-Wall', '-Wextra',
                    '-Werror', '-I', str(repo/'ios'), str(Path(__file__).with_name('test-session-environment.c')),
                    '-o', str(binary)], check=True)
    subprocess.run([str(binary)], check=True)
    print('PASS session environment isolation (100 restores)')

# This test compiles an Objective-C/Foundation fixture and exercises the iOS
# selector in cold processes.  It is an Apple-platform test and cannot run on
# Windows or Linux.  Keep the test discoverable while avoiding a misleading
# failure caused by a missing Apple clang/Foundation SDK.
if platform.system() != 'Darwin':
    print('SKIP iOS selector test: Apple clang/Foundation SDK is required')
    raise SystemExit(0)

driver = r'''
#import <Foundation/Foundation.h>
#import <CommonCrypto/CommonDigest.h>
#include <assert.h>
#include <stdatomic.h>
static NSString *testRoot(void) { return [NSString stringWithUTF8String:getenv("TESTROOT")]; }
static int progress;
#if !NCLR_SINGLE_CORE
int32_t nclr_run_baseline_263_catalog(const char *p,int32_t w,const char *m){return w;}
#endif
void NCLRAssemblyProgress(int d,int t){progress=d+t;}
int32_t nclr_glass_frame(const uint8_t *b,size_t n){return (int)n;}
int32_t nclr_present_mod_panel(const uint8_t *i,size_t n,const uint8_t *b,size_t l){return (int)(n+l);}
''' + selector + documents + instances + profile + scope_driver + r'''
int main(int argc, char **argv) {
    @autoreleasepool {
        assert([supportForHome(@"/Documents/instances/old") isEqual:@"nclr-mod-community"]);
        assert([supportForHome(@"/Documents/NCLR-26.4.1/instances/new") isEqual:@"nclr-mod-community-26.4.1"]);
        assert([supportForHome(@"/Documents/instances/NCLR-26.4.1") isEqual:@"nclr-mod-community"]);
        NSUserDefaults *prefs=NSUserDefaults.standardUserDefaults;
        [prefs removeObjectForKey:NCLRNextEngineKey];
        assert(NCLRShouldChooseAtLaunch()==[NSFileManager.defaultManager fileExistsAtPath:NCLREngineBinary()]);
        NCLRDidBindLauncher=YES;
        assert(!NCLRShouldChooseAtLaunch());
        NSString *requested=[NSString stringWithUTF8String:argv[1]];
        if (requested.length) [prefs setObject:requested forKey:NCLRNextEngineKey];
        NSString *expected=[NSString stringWithUTF8String:argv[2]];
        assert([NCLRLinkedGame isEqual:expected]);
        BOOL modern=[expected isEqual:@"26.4.1"];
        assert([NCLRDocuments() hasSuffix:@"NCLR-26.4.1"]==modern);
#if NCLR_SINGLE_CORE
        assert(NCLRActiveFramework() == RTLD_MAIN_ONLY);
        assert(NCLRAvailableSharedHost() == RTLD_MAIN_ONLY);
        assert(nclr_host_catalog(0x40000014u,"p",777,"m")==777);
        assert(nclr_host_catalog(20,"p",779,"m")==779);
        assert(nclr_host_catalog(0x40000014u,"p",779,"m")==4);
        assert(nclr_host_catalog(0x80000014u,"p",777,"m")==4);
#endif
        if (modern) {
            int (*probe)(void)=dlsym(NCLRActiveFramework(),"test_callbacks");
            assert(probe && probe()==9 && progress==7);
        } else if ([requested isEqual:@"26.4.1"]) {
            assert(![prefs objectForKey:NCLRNextEngineKey]);
        }
        [prefs setObject:NCLROtherGame forKey:NCLRNextEngineKey];
        assert([NCLRLinkedGame isEqual:expected]);
        for (NSString *v in @[@"26.3",@"26.4.1"]) {
            NSData *data=[NSData dataWithContentsOfFile:[NSString stringWithFormat:@"%@/%@.json",[NSString stringWithUTF8String:argv[3]],v]];
            assert(NCLRValidProfile(data,v));
            NSDictionary *resource = @{@"minecraft":v, @"data_version":[v isEqual:@"26.3"] ? @5023 : @5141};
            NSString *manifest = [testRoot() stringByAppendingPathComponent:@"horizon-resources.json"];
            assert([[NSJSONSerialization dataWithJSONObject:resource options:0 error:nil] writeToFile:manifest atomically:YES]);
#if NCLR_SINGLE_CORE
            assert(!NCLRResourcesMatch(testRoot(),v));
            NSMutableDictionary *fresh = [resource mutableCopy];
            fresh[@"schema"] = @7;
            fresh[@"nclr_table_schema"] = @1;
            assert([[NSJSONSerialization dataWithJSONObject:fresh options:0 error:nil] writeToFile:manifest atomically:YES]);
            assert(!NCLRResourcesMatch(testRoot(),v));
            fresh[@"nclr_table_schema"] = @2;
            assert([[NSJSONSerialization dataWithJSONObject:fresh options:0 error:nil] writeToFile:manifest atomically:YES]);
            NSString *catalog = [testRoot() stringByAppendingPathComponent:@"damage-catalog.json"];
            NSDictionary *mixed = @{@"data_version":[v isEqual:@"26.3"] ? @5141 : @5023};
            assert([[NSJSONSerialization dataWithJSONObject:mixed options:0 error:nil] writeToFile:catalog atomically:YES]);
            assert(!NCLRResourcesMatch(testRoot(),v));
            assert([[NSJSONSerialization dataWithJSONObject:resource options:0 error:nil] writeToFile:catalog atomically:YES]);
#endif
            assert(NCLRResourcesMatch(testRoot(),v));
            assert(!NCLRResourcesMatch(testRoot(),[v isEqual:@"26.3"] ? @"26.4.1" : @"26.3"));
            assert(!NCLRValidProfile(data,[v isEqual:@"26.3"]?@"26.4.1":@"26.3"));
        }
        if (modern) {
            void *original = NCLRActiveFramework();
            NSFileManager *fm = NSFileManager.defaultManager;
            for (NSString *v in @[@"26.4.1",@"26.3",@"26.4.1",@"26.3",@"26.4.1"]) {
                setenv("HORIZON_HOME", "previous-instance", 1);
                assert(NCLRSelectFramework(v));
                assert(!getenv("HORIZON_HOME"));
                NSString *key = NCLRVersionKey(@"NCLRRunningSharedPacks");
                NSString *expectedKey = [v isEqual:@"26.3"] ? @"NCLRRunningSharedPacks" : @"NCLR-26.4.1.NCLRRunningSharedPacks";
                assert([key isEqual:expectedKey]);
                for (NSString *folder in @[@"saves",@"horizon-mods",@"versions",@"config"]) {
                    assert([fm createDirectoryAtPath:folder withIntermediateDirectories:YES attributes:nil error:nil]);
                    NSString *file=[folder stringByAppendingPathComponent:@"same-name"];
                    if (![fm fileExistsAtPath:file])
                        assert([v writeToFile:file atomically:YES encoding:NSUTF8StringEncoding error:nil]);
                    NSString *path=[NCLRDocuments() stringByAppendingPathComponent:file];
                    assert([[NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil] isEqual:v]);
                }
            }
            NSMutableSet *homes = [NSMutableSet set];
            for (NSString *engine in @[@"26.3", @"26.4.1"]) {
                assert(NCLRSelectFramework(engine));
                for (NSString *name in @[@"A", @"B"]) {
                    NCLRStore *store = [NCLRStore new];
                    NCLRVersion *v = [NCLRVersion fromDictionary:@{@"identifier":name, @"name":name, @"gameVersion":engine}];
                    store.selected = v;
                    store.packTrialID = v.storageID;
                    store.packReadyID = @"previous";
                    assert([store confirmPack:@"stale"] && [store.packTrialID isEqual:v.storageID]);
                    setenv("TEST_PERSIST_FAIL", "1", 1);
                    assert(![store confirmPack:v.storageID]);
                    assert([store.packReadyID isEqual:@"previous"] && [store.packTrialID isEqual:v.storageID]);
                    unsetenv("TEST_PERSIST_FAIL");
                    assert([store confirmPack:v.storageID]);
                    assert([store.packReadyID isEqual:v.storageID] && !store.packTrialID);
                    assert(v.useSharedKeymap && v.useSharedResources && !v.useSharedGameSettings);
                    assert([store prepareDirectoryForVersion:v]);
                    NSString *home = store.instanceDirectory;
                    [homes addObject:home];
                    assert([store.resourceHome isEqual:NCLRDocuments()]);
                    assert([store.modsDirectory isEqual:[home stringByAppendingPathComponent:@"horizon-mods"]]);
                    assert(!NCLRValidInstanceFolder(@"../A"));
                    NSString *key = [home stringByAppendingPathComponent:@"keymap.json"];
                    assert([[fm destinationOfSymbolicLinkAtPath:key error:nil] isEqual:@"../../keymap.json"]);
                    v.useSharedKeymap = v.useSharedResources = NO;
                    assert([store prepareDirectoryForVersion:v]);
                    assert([store.resourceHome isEqual:home]);
                    assert(![fm destinationOfSymbolicLinkAtPath:key error:nil]);
                    assert([home writeToFile:key atomically:YES encoding:NSUTF8StringEncoding error:nil]);
                    v.useSharedKeymap = YES;
                    assert([store prepareDirectoryForVersion:v]);
                    v.useSharedKeymap = NO;
                    assert([store prepareDirectoryForVersion:v]);
                    assert([[NSString stringWithContentsOfFile:key encoding:NSUTF8StringEncoding error:nil] isEqual:home]);
                    v.storageID = NSUUID.UUID.UUIDString;
                    assert(![store prepareDirectoryForVersion:v]);
                }
                NCLRStore *bindStore = [NCLRStore new];
                NCLRVersion *native = [NCLRVersion fromDictionary:@{@"identifier":[@"Legacy" stringByAppendingString:engine], @"name":@"Legacy", @"gameVersion":engine}];
                native.useSharedResources = native.useSharedKeymap = NO;
                NCLRVersion *spare = [NCLRVersion fromDictionary:@{@"identifier":[@"Spare" stringByAppendingString:engine], @"name":@"Spare", @"gameVersion":engine}];
                spare.useSharedResources = spare.useSharedKeymap = NO;
                bindStore.versions = [@[native, spare] mutableCopy];
                bindStore.selectedVersion = spare.identifier;
                bindStore.selected = spare;
                assert([bindStore prepareDirectoryForVersion:native]);
                assert([bindStore prepareDirectoryForVersion:spare]);
                NSString *nativeHome = [bindStore.versionsDirectory stringByAppendingPathComponent:native.identifier];
                NSString *binding = [nativeHome stringByAppendingPathComponent:@".nclr-version-pack"];
                NSString *mod = [nativeHome stringByAppendingPathComponent:@"horizon-mods/legacy.jar"];
                NSString *save = [nativeHome stringByAppendingPathComponent:@"saves/world/level.dat"];
                [NCLRCreateDirectory([mod stringByDeletingLastPathComponent])];
                [NCLRCreateDirectory([save stringByDeletingLastPathComponent])];
                assert([@"mod" writeToFile:mod atomically:YES encoding:NSUTF8StringEncoding error:nil]);
                assert([@"save" writeToFile:save atomically:YES encoding:NSUTF8StringEncoding error:nil]);
                NSString *digest = @"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
                assert([bindStore canBindExistingVersion:native]);
                assert([bindStore canBindExistingVersion:spare]);
                assert(![bindStore bindExistingVersion:native toPackHash:@"bad"]);
                assert(![fm fileExistsAtPath:binding] && native.runtimeHash.length == 0);
                assert([bindStore bindExistingVersion:native toPackHash:digest]);
                assert([native.runtimeHash isEqual:digest]);
                assert([bindStore.selectedVersion isEqual:native.identifier]);
                assert([[NSString stringWithContentsOfFile:binding encoding:NSUTF8StringEncoding error:nil] isEqual:digest]);
                assert([[NSString stringWithContentsOfFile:mod encoding:NSUTF8StringEncoding error:nil] isEqual:@"mod"]);
                assert([[NSString stringWithContentsOfFile:save encoding:NSUTF8StringEncoding error:nil] isEqual:@"save"]);
                assert(![bindStore canBindExistingVersion:native]);
                setenv("TEST_PERSIST_FAIL", "1", 1);
                assert(![bindStore bindExistingVersion:spare toPackHash:digest]);
                unsetenv("TEST_PERSIST_FAIL");
                assert(spare.runtimeHash.length == 0);
                assert([bindStore.selectedVersion isEqual:native.identifier]);
                NSString *spareBinding = [[bindStore.versionsDirectory stringByAppendingPathComponent:spare.identifier] stringByAppendingPathComponent:@".nclr-version-pack"];
                assert(![fm fileExistsAtPath:spareBinding]);
            }
            assert(homes.count == 4);
            assert(NCLRSelectFramework(@"26.3") && NCLRActiveFramework()==(NCLR_SINGLE_CORE ? original : NULL));
            assert([NCLRLinkedGame isEqual:@"26.3"]);
            assert(![NCLRDocuments() hasSuffix:@"NCLR-26.4.1"]);
            assert(NCLRSelectFramework(@"26.4.1") && NCLRActiveFramework()==original);
            assert([NCLRDocuments() hasSuffix:@"NCLR-26.4.1"]);
            assert(!NCLRSelectFramework(@"unknown") && NCLRActiveFramework()==original);
        }
        [prefs removeObjectForKey:NCLRNextEngineKey];
        NSLog(@"PASS %@ -> %@",requested,expected);
    }
}
'''
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    exe=root/'selector'
    lib=root/'Horizon264.framework/Horizon264'
    lib.parent.mkdir()
    (root/'test.m').write_text(driver)
    def run(*args):
        subprocess.run(args,cwd=root,check=True,env=dict(os.environ,TESTROOT=tmp))
    run('clang','-fobjc-arc','-fblocks','-I',repo/'ios','test.m','-framework','Foundation','-o',exe)
    def check(request,expected):
        run(exe,request,expected,repo/'horizon-26.4.1/website/download/engines')
    check('', '26.3')
    check('26.4.1','26.3')
    for mode in ('partial','wrong','valid'):
        code = '#include <stdlib.h>\n#include <string.h>\n#include "engine_host.c"\n'
        for name in symbols:
            if name=='horizon_ios_mod_target_versions':
                version='26.3' if mode=='wrong' else '26.4.1'
                code += 'char *'+name+'(void){return strdup("{\\"game\\":\\"'+version+'\\"}");}\n'
            elif name=='horizon_ios_free_string':
                code += 'void '+name+'(char *s){free(s);}\n'
            elif name!='horizon_ios_run' or mode!='partial':
                code += 'void '+name+'(void){}\n'
        code+='int test_callbacks(void){NCLRAssemblyProgress(3,4);return nclr_glass_frame(NULL,2)+nclr_present_mod_panel(NULL,3,NULL,4);}\n'
        (root/'fixture.c').write_text(code)
        run('clang','-dynamiclib','-I',repo/'ios','fixture.c','-o',lib)
        check('26.4.1','26.4.1' if mode=='valid' else '26.3')
    check('26.3','26.3')

    # A single executable must select both isolated homes with no framework present.
    lib.unlink()
    static = code.replace('#include "engine_host.c"', """
#include <stdint.h>
void NCLRAssemblyProgress(int,int);
int32_t nclr_glass_frame(const uint8_t *,size_t);
int32_t nclr_present_mod_panel(const uint8_t *,size_t,const uint8_t *,size_t);
uint32_t nclr_run_baseline_264_abi(void){return 21;}
int32_t nclr_run_baseline_264_catalog(const char *p,int32_t w,const char *m){return w;}
void nclr_run_baseline_264(void){}
void nclr_run_baseline_264_verified(void){}
void nclr_run_baseline_264_resume(void){}
void nclr_run_baseline_264_resume_status(void){}
""")
    (root/'static.c').write_text(static)
    run('clang','-DNCLR_SINGLE_CORE=1','-fobjc-arc','-fblocks','-I',repo/'ios','test.m',
        'static.c','-Wl,-export_dynamic','-framework','Foundation','-o',exe)
    for version in ('26.3','26.4.1'):
        check(version,version)

    # The executable reports 26.4.1 even when the selected game is 26.3.
    downloads = (repo/'ios/NCLRDownloadCenter.swift').read_text()
    warning = downloads[downloads.index('private func modVersionWarning('):downloads.index('private func compatibilityDescription(')]
    (root/'warning.swift').write_text("""
import Foundation
struct NCLRResourceVersion {
    let gameVersions: [String]
    var apiVersion: String? = "0.2"
    var nclrVersions: [String] = []
}
func NCLRModTargetVersions() -> [String: Any] { ["game":"26.4.1", "api":"0.2"] }
""" + warning + """
for game in ["26.3", "26.4.1", "26.3"] {
    let target = NCLRResourceVersion(gameVersions:[game])
    precondition(modVersionWarning(target, currentGame:game) == nil)
    precondition(modVersionWarning(target, currentGame:game == "26.3" ? "26.4.1" : "26.3") != nil)
    let wrongAPI = NCLRResourceVersion(gameVersions:[game], apiVersion:"0.1")
    precondition(modVersionWarning(wrongAPI, currentGame:game) != nil)
}
""")
    run('swift', 'warning.swift')

    # Run the production download scope calculation without UIKit or network access.
    swift = (repo/'ios/NCLRDownloadCenter.swift').read_text()
    scope = swift[swift.index('    static func installScope('):swift.index('    static func all() -> [NCLRInstalledAssociation]')]
    fixture = '''
import Foundation
enum NCLRResourceSource { case community, modrinth }
enum Catalog {
''' + scope + '''
}
let docs = CommandLine.arguments[1]
let id = UUID().uuidString
for modern in [false, true] {
    let root = modern ? docs + "/NCLR-26.4.1" : docs
    let other = modern ? docs : docs + "/NCLR-26.4.1"
    let home = root + "/version/download-test"
    try FileManager.default.createDirectory(atPath: home, withIntermediateDirectories: true)
    func check(_ source: NCLRResourceSource, _ target: String, _ expected: String) {
        precondition(Catalog.installScope(source: source, gameHome: home, resourceHome: target, documents: docs) == expected)
    }
    check(.community, root, "missing")
    try id.write(toFile: home + "/.nclr-instance-id", atomically: true, encoding: .utf8)
    let prefix = modern ? "26.4.1:" : ""
    check(.community, root, prefix + id)
    check(.modrinth, home, prefix + id)
    check(.modrinth, root, prefix + "shared")
    check(.modrinth, other, "missing")
    check(.modrinth, other + "/version/download-test", "missing")
}
print("PASS isolated download destinations")
'''
    (root/'downloads.swift').write_text(fixture)
    run('xcrun','swift','downloads.swift',tmp)
