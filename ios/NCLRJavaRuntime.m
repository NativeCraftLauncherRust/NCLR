#import "NCLRJavaRuntime.h"

#if NCLR_JAVA_RUNTIME_ENABLED
#include <jni.h>
#include <dlfcn.h>
static NSString *NCLRJavaRuntimeError;
static BOOL NCLRJavaRuntimeStarted;

static void NCLRJavaLog(JNIEnv *env, jclass unusedClass, jstring message) {
    (void)unusedClass;
    if (!message) return;
    const char *value = (*env)->GetStringUTFChars(env, message, NULL);
    if (!value) return;
    NSLog(@"NCLR Java: %s", value);
    (*env)->ReleaseStringUTFChars(env, message, value);
}

static NSString *NCLRJavaException(JNIEnv *env, NSString *prefix) {
    if (!(*env)->ExceptionCheck(env)) return prefix;
    (*env)->ExceptionDescribe(env);
    (*env)->ExceptionClear(env);
    return [prefix stringByAppendingString:@"（Java 异常，详见系统日志）"];
}

static NSString *NCLRJavaBootstrap(JNIEnv *env) {
    jclass bridge = (*env)->FindClass(env, "NCLRBridge");
    if (!bridge) return NCLRJavaException(env, @"Java 启动类加载失败。");
    JNINativeMethod nativeLog = {
        .name = "nativeLog",
        .signature = "(Ljava/lang/String;)V",
        .fnPtr = (void *)NCLRJavaLog,
    };
    if ((*env)->RegisterNatives(env, bridge, &nativeLog, 1) != JNI_OK)
        return NCLRJavaException(env, @"Java 原生方法注册失败。");
    jmethodID bootstrap = (*env)->GetStaticMethodID(env, bridge, "bootstrap", "()V");
    if (!bootstrap) return NCLRJavaException(env, @"Java 启动入口缺失。");
    (*env)->CallStaticVoidMethod(env, bridge, bootstrap);
    return (*env)->ExceptionCheck(env) ? NCLRJavaException(env, @"Java 启动检查失败。") : nil;
}

static NSString *NCLRJavaCreateRuntime(NSString *bundlePath, NSString *gameDirectory) {
    // HotSpot's statically linked iOS build resolves its boot classes against
    // the executable's sibling lib/ before parsing -Djava.home.
    NSString *javaHome = [bundlePath stringByAppendingPathComponent:@"lib"];
    NSString *bridgeJar = [bundlePath stringByAppendingPathComponent:@"java-runtime/NCLRBridge.jar"];
    for (NSString *required in @[
        [javaHome stringByAppendingPathComponent:@"modules/java.base/java/lang/Object.class"],
        [javaHome stringByAppendingPathComponent:@"conf/security/java.security"],
        [javaHome stringByAppendingPathComponent:@"lib/tzdb.dat"],
        bridgeJar,
    ]) {
        if (![NSFileManager.defaultManager isReadableFileAtPath:required])
            return [NSString stringWithFormat:@"IPA 缺少 Java 运行资源 %@。", required.lastPathComponent];
    }
    const char *symbols[] = {
        "JDK_Canonicalize", "JIMAGE_Open", "JIMAGE_Close",
        "JIMAGE_FindResource", "JIMAGE_GetResource", "ZIP_Open", "ZIP_Close",
        "ZIP_FindEntry", "ZIP_ReadEntry", "ZIP_FreeEntry", "ZIP_CRC32",
        "JNI_OnLoad_java", "JNI_OnLoad_zip", "JNI_OnLoad_net", "JNI_OnLoad_nio", "JNI_OnLoad_management",
    };
    for (size_t i = 0; i < sizeof(symbols) / sizeof(symbols[0]); i++) {
        if (!dlsym(RTLD_DEFAULT, symbols[i]))
            return [NSString stringWithFormat:@"Java 运行时缺少原生符号 %s。", symbols[i]];
    }
    // Fabric Loader and its libraries travel in the bundle: the JVM's class path names
    // them from the first class, so the bridge can start Fabric without a download.
    NSMutableArray<NSString *> *classPath = [NSMutableArray arrayWithObject:bridgeJar];
    NSString *libDirectory = [bundlePath stringByAppendingPathComponent:@"java-runtime/lib"];
    NSArray<NSString *> *libs = [NSFileManager.defaultManager contentsOfDirectoryAtPath:libDirectory error:nil];
    for (NSString *lib in [libs sortedArrayUsingSelector:@selector(compare:)]) {
        if ([lib.pathExtension.lowercaseString isEqualToString:@"jar"])
            [classPath addObject:[libDirectory stringByAppendingPathComponent:lib]];
    }
    __attribute__((objc_precise_lifetime)) NSArray<NSString *> *values = @[
        @"-Xint", @"-Xrs", @"-Xms16m", @"-Xmx256m", @"-Xss2m", @"-XX:+UseSerialGC", @"-Xshare:off",
        @"-Djava.awt.headless=true", @"-Dhorizon.bridge=1",
        [@"-Djava.class.path=" stringByAppendingString:[classPath componentsJoinedByString:@":"]],
        [@"-Djava.home=" stringByAppendingString:javaHome],
        [@"-Duser.dir=" stringByAppendingString:gameDirectory],
        [@"-Djava.io.tmpdir=" stringByAppendingString:NSTemporaryDirectory()],
    ];
    JavaVMOption options[values.count];
    memset(options, 0, sizeof(options));
    for (NSUInteger i = 0; i < values.count; i++) options[i].optionString = (char *)values[i].UTF8String;
    JavaVMInitArgs arguments = {
        .version = JNI_VERSION_1_8, .nOptions = (jint)values.count,
        .options = options, .ignoreUnrecognized = JNI_FALSE,
    };
    JavaVM *vm = NULL;
    JNIEnv *env = NULL;
    jint result = JNI_CreateJavaVM(&vm, (void **)&env, &arguments);
    if (result != JNI_OK || !vm || !env)
        return [NSString stringWithFormat:@"OpenJDK Zero 初始化失败（JNI 状态 %d）。", result];
    NCLRJavaRuntimeStarted = YES;
    NSString *error = NCLRJavaBootstrap(env);
    if ((*vm)->DetachCurrentThread(vm) != JNI_OK && !error)
        return @"Java 启动线程无法从 JVM 分离。";
    return error;
}
#endif

BOOL NCLRJavaRuntimeStart(NSString *bundlePath, NSString *gameDirectory, NSString **errorMessage) {
#if NCLR_JAVA_RUNTIME_ENABLED
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        NCLRJavaRuntimeError = NCLRJavaCreateRuntime(bundlePath, gameDirectory);
    });
    if (errorMessage) *errorMessage = NCLRJavaRuntimeError;
    return !NCLRJavaRuntimeError;
#else
    if (errorMessage) *errorMessage = @"当前 IPA 未包含 OpenJDK Zero 运行时。";
    return NO;
#endif
}

BOOL NCLRJavaRuntimeHasStarted(void) {
#if NCLR_JAVA_RUNTIME_ENABLED
    return NCLRJavaRuntimeStarted;
#else
    return NO;
#endif
}
