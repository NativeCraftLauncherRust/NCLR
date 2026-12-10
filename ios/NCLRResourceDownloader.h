#import <Foundation/Foundation.h>

extern NSString *const NCLRResourceStorageErrorDomain;

BOOL NCLRIsResourceSHA1(NSString *value);
BOOL NCLRResourceDataMatches(NSData *data, NSString *sha1, NSNumber *size);
NSString *NCLRResourceSHA1(NSData *data);
NSData *NCLRResourceReadVerified(NSString *path, NSString *sha1, NSNumber *size);

typedef void (^NCLRDownloadProgress)(unsigned long long bytes, NSString *host);

@interface NCLRResourceDownloader : NSObject
- (instancetype)initWithConcurrency:(NSInteger)concurrency;
- (instancetype)initWithConfiguration:(NSURLSessionConfiguration *)configuration;
- (NSData *)fetchResource:(NSURL *)officialURL
                   toPath:(NSString *)destination
                     sha1:(NSString *)sha1
                     size:(NSNumber *)size
             preferMirror:(BOOL)preferMirror
               usedMirror:(BOOL *)usedMirror
                 progress:(NCLRDownloadProgress)progress
                    error:(NSError **)error;
- (void)invalidate;
@end
