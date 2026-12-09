#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

/// Validates JAR contents without extracting or executing user code.
FOUNDATION_EXPORT NSDictionary * _Nullable NCLRJavaModInspect(NSString *path, NSError * _Nullable * _Nullable error);
/// Copies into private staging, validates, checks duplicate IDs, then atomically installs.
FOUNDATION_EXPORT NSDictionary * _Nullable NCLRJavaModImport(NSURL *source, NSString *directory, NSError * _Nullable * _Nullable error);
FOUNDATION_EXPORT NSString *NCLRJavaModDetails(NSDictionary *metadata);

NS_ASSUME_NONNULL_END
