#import <UIKit/UIKit.h>
#include <jni.h>
#include <dlfcn.h>
#include <sys/sysctl.h>
#include <unistd.h>

static jint roundTrip(JNIEnv *env, jclass type, jint value) {
    jmethodID callback = (*env)->GetStaticMethodID(env, type, "callback", "(I)I");
    if (!callback) return 0;
    jint result = (*env)->CallStaticIntMethod(env, type, callback, value);
    if ((*env)->ExceptionCheck(env)) return 0;
    return result + 1;
}

static BOOL debuggerAttached(void) {
    int query[] = {CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()};
    struct kinfo_proc process = {0};
    size_t size = sizeof(process);
    if (sysctl(query, 4, &process, &size, NULL, 0) != 0) return YES;
    return (process.kp_proc.p_flag & P_TRACED) != 0;
}

static NSString *runProbe(NSString *directory) {
    if (debuggerAttached()) return @"FAIL debugger attached or process state unavailable";
    NSString *resources = NSBundle.mainBundle.resourcePath;
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *payload = [directory stringByAppendingPathComponent:@"ProbePayload.jar"];
    if (![files fileExistsAtPath:payload]) {
        NSError *error = nil;
        if (![files copyItemAtPath:[resources stringByAppendingPathComponent:@"ProbePayload.jar"]
                           toPath:payload error:&error]) return error.description;
    }
    NSString *classpath = [@"-Djava.class.path=" stringByAppendingString:
                          [resources stringByAppendingPathComponent:@"RuntimeProbe.jar"]];
    NSString *javaHome = [@"-Djava.home=" stringByAppendingString:
                          [resources stringByAppendingPathComponent:@"lib"]];
    NSString *temporary = [@"-Djava.io.tmpdir=" stringByAppendingString:NSTemporaryDirectory()];
    JavaVMOption options[] = {
        {.optionString = "-Xint"},
        {.optionString = "-Xms16m"},
        {.optionString = "-Xmx128m"},
        {.optionString = "-Xss2m"},
        {.optionString = "-XX:+UseSerialGC"},
        {.optionString = "-Xshare:off"},
        {.optionString = "-Xcheck:jni"},
        {.optionString = (char *)classpath.UTF8String},
        {.optionString = (char *)javaHome.UTF8String},
        {.optionString = (char *)temporary.UTF8String}
    };
    JavaVMInitArgs arguments = {.version = JNI_VERSION_1_8,
        .nOptions = sizeof(options) / sizeof(options[0]), .options = options,
        .ignoreUnrecognized = JNI_FALSE};
    JavaVM *vm = NULL;
    JNIEnv *env = NULL;
    const char *requiredSymbols[] = {
        "JDK_Canonicalize", "JIMAGE_Open", "JIMAGE_Close",
        "JIMAGE_FindResource", "JIMAGE_GetResource", "ZIP_Open",
        "ZIP_Close", "ZIP_FindEntry", "ZIP_ReadEntry", "ZIP_FreeEntry",
        "ZIP_CRC32", "JNI_OnLoad_java", "JNI_OnLoad_zip",
        "JNI_OnLoad_net", "JNI_OnLoad_nio"
    };
    for (size_t index = 0; index < sizeof(requiredSymbols) / sizeof(requiredSymbols[0]); index++) {
        if (!dlsym(RTLD_DEFAULT, requiredSymbols[index])) {
            return [NSString stringWithFormat:@"FAIL missing runtime symbol %s", requiredSymbols[index]];
        }
    }
    fprintf(stderr, "PROBE debugger=false JNI_CreateJavaVM begin\n");
    jint status = JNI_CreateJavaVM(&vm, (void **)&env, &arguments);
    if (status != JNI_OK) return [NSString stringWithFormat:@"FAIL JNI_CreateJavaVM %d", status];
    NSString *report = nil;
    jclass type = (*env)->FindClass(env, "RuntimeProbe");
    if (!type) goto exception;
    JNINativeMethod native = {.name = "nativeRoundTrip", .signature = "(I)I", .fnPtr = roundTrip};
    if ((*env)->RegisterNatives(env, type, &native, 1) != JNI_OK) goto exception;
    jmethodID run = (*env)->GetStaticMethodID(env, type, "run", "(Ljava/lang/String;)Ljava/lang/String;");
    if (!run) goto exception;
    jstring path = (*env)->NewStringUTF(env, directory.UTF8String);
    if (!path) goto exception;
    jstring result = (*env)->CallStaticObjectMethod(env, type, run, path);
    if ((*env)->ExceptionCheck(env)) goto exception;
    if (!result) return @"FAIL Java returned null";
    const char *value = (*env)->GetStringUTFChars(env, result, NULL);
    if (!value) goto exception;
    report = [NSString stringWithUTF8String:value];
    (*env)->ReleaseStringUTFChars(env, result, value);
    (*env)->DeleteLocalRef(env, result);
    (*env)->DeleteLocalRef(env, path);
    (*env)->DeleteLocalRef(env, type);
    (*vm)->DetachCurrentThread(vm);
    return report;
exception:
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionDescribe(env);
        (*env)->ExceptionClear(env);
    }
    (*vm)->DetachCurrentThread(vm);
    return @"FAIL JNI or Java exception, see runtime.log";
}

@interface ProbeViewController : UIViewController
@end

@implementation ProbeViewController
- (void)viewDidLoad {
    [super viewDidLoad];
    UITextView *text = [[UITextView alloc] initWithFrame:self.view.bounds];
    text.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
    text.editable = NO;
    text.backgroundColor = UIColor.systemBackgroundColor;
    text.text = @"NCLR Java Runtime Probe\nRunning on device…";
    self.view = text;
    NSString *directory = NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES).firstObject;
    NSString *log = [directory stringByAppendingPathComponent:@"runtime.log"];
    freopen(log.fileSystemRepresentation, "w", stdout);
    dup2(fileno(stdout), fileno(stderr));
    setvbuf(stdout, NULL, _IONBF, 0);
    setvbuf(stderr, NULL, _IONBF, 0);
    [@"RUNNING debugger check pending" writeToFile:[directory stringByAppendingPathComponent:@"result.txt"]
                                      atomically:YES encoding:NSUTF8StringEncoding error:nil];
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        @autoreleasepool {
            NSString *report = runProbe(directory);
            [report writeToFile:[directory stringByAppendingPathComponent:@"result.txt"]
                    atomically:YES encoding:NSUTF8StringEncoding error:nil];
            fprintf(stderr, "%s\n", report.UTF8String);
            dispatch_async(dispatch_get_main_queue(), ^{ text.text = report; });
        }
    });
}
@end

@interface ProbeDelegate : UIResponder <UIApplicationDelegate>
@property(nonatomic, strong) ProbeViewController *probeController;
@end

@implementation ProbeDelegate
@end

@interface ProbeSceneDelegate : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end

@implementation ProbeSceneDelegate
- (void)scene:(UIScene *)scene willConnectToSession:(UISceneSession *)session
      options:(UISceneConnectionOptions *)connectionOptions {
    if (![scene isKindOfClass:UIWindowScene.class]) return;
    ProbeDelegate *delegate = (ProbeDelegate *)UIApplication.sharedApplication.delegate;
    if (!delegate.probeController) delegate.probeController = [ProbeViewController new];
    self.window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene *)scene];
    self.window.rootViewController = delegate.probeController;
    [self.window makeKeyAndVisible];
}
@end

int main(int argc, char **argv) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(ProbeDelegate.class));
    }
}
