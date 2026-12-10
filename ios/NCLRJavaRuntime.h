#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

/// Call off the main thread. The application bundle contains the immutable
/// Java home and bootstrap JAR.
FOUNDATION_EXPORT BOOL NCLRJavaRuntimeStart(NSString *bundlePath, NSString *gameDirectory,
                                            NSString * _Nullable * _Nullable errorMessage);

/// Whether the shell already created the JVM. iOS allows one JVM per process; the bridge
/// must reuse this one instead of calling JNI_CreateJavaVM again.
FOUNDATION_EXPORT BOOL NCLRJavaRuntimeHasStarted(void);

NS_ASSUME_NONNULL_END
