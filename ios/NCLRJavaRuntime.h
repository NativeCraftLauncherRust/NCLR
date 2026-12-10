#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

/// Call off the main thread. The application bundle contains the immutable
/// Java home and bootstrap JAR.
FOUNDATION_EXPORT BOOL NCLRJavaRuntimeStart(NSString *bundlePath,
                                            NSString * _Nullable * _Nullable errorMessage);

NS_ASSUME_NONNULL_END
