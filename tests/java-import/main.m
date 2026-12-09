#import <Foundation/Foundation.h>
#import "NCLRJavaMods.h"

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        if (argc < 3) return 2;
        NSString *operation = @(argv[1]);
        NSString *path = @(argv[2]);
        NSError *error = nil;
        NSDictionary *info;
        if ([operation isEqual:@"import"] && argc == 4) {
            info = NCLRJavaModImport([NSURL fileURLWithPath:path], @(argv[3]), &error);
        } else if ([operation isEqual:@"race"] && argc == 4) {
            dispatch_group_t group = dispatch_group_create();
            NSLock *lock = [NSLock new];
            __block NSUInteger successes = 0;
            for (int i = 0; i < 4; i++) {
                dispatch_group_async(group, dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0), ^{
                    @autoreleasepool {
                        NSError *problem = nil;
                        NSString *name = [NSString stringWithFormat:@"race%d.jar", i];
                        NSDictionary *result = NCLRJavaModImport([NSURL fileURLWithPath:[path stringByAppendingPathComponent:name]], @(argv[3]), &problem);
                        [lock lock];
                        if (result) successes++;
                        [lock unlock];
                    }
                });
            }
            dispatch_group_wait(group, DISPATCH_TIME_FOREVER);
            info = @{@"successes": @(successes)};
        } else {
            info = NCLRJavaModInspect(path, &error);
        }
        NSDictionary *output = info ?: @{@"error": error.localizedDescription ?: @"unknown"};
        if (info && ![operation isEqual:@"race"]) {
            NSMutableDictionary *described = [info mutableCopy];
            described[@"details"] = NCLRJavaModDetails(info);
            output = described;
        }
        NSData *json = [NSJSONSerialization dataWithJSONObject:output options:NSJSONWritingSortedKeys error:nil];
        fwrite(json.bytes, 1, json.length, stdout);
        fputc('\n', stdout);
        return info ? 0 : 1;
    }
}
