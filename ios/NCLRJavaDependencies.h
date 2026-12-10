#import <Foundation/Foundation.h>

typedef BOOL (^NCLRPrepareJavaFile)(NSString *path, NSDictionary *metadata, float start, float end, NSString **error);

// Returns an error description on failure. Each callback ensures a single pinned file is ready.
NSString *NCLRPrepareJavaDependencies(NSData *manifest, NSString *cache, NCLRPrepareJavaFile prepareFile);
