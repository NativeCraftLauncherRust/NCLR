// Foundation host harness. The iOS bridge supplies the Rust HMod metadata
// reader on device. The test driver supplies metadata from the fixture TOML.
#import "../ios/NCLRInstancePack.h"
#import "../ios/NCLRLocalLibrary.h"
#include <stdio.h>

static NSDictionary *mods;
static NSDictionary *readMod(NSString *path) {
    return mods[path.lastPathComponent];
}

// On iOS NCLRReadGameMenu calls the same Rust inspect operation through FFI.
static NSDictionary *readMenu(NSString *folder) {
    NSString *cli = NSProcessInfo.processInfo.environment[@"NCLR_TEST_MENU_CLI"];
    if (!cli) return nil;
    NSTask *task = [NSTask new];
    task.executableURL = [NSURL fileURLWithPath:cli];
    task.arguments = @[@"inspect", folder, @""];
    NSPipe *pipe = [NSPipe pipe];
    task.standardOutput = pipe;
    if (![task launchAndReturnError:NULL]) return nil;
    NSData *data = [pipe.fileHandleForReading readDataToEndOfFile];
    [task waitUntilExit];
    return task.terminationStatus ? nil : [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
}

int main(int argc, const char **argv) {
    @autoreleasepool {
        if (argc != 5) return 2;
        NSArray *args = NSProcessInfo.processInfo.arguments;
        NSDictionary *request = [NSJSONSerialization JSONObjectWithData:[NSData dataWithContentsOfFile:args[2]]
            options:0 error:NULL];
        mods = request[@"mods"];
        NSError *error = nil;
        if ([args[1] isEqual:@"library"]) {
            NSDictionary *entries = NCLRLibraryFiles(args[3], [args[4] hasSuffix:@"art"]);
            NSData *json = [NSJSONSerialization dataWithJSONObject:[entries allKeys] options:0 error:NULL];
            puts([[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding].UTF8String);
            return 0;
        }
        if ([args[1] isEqual:@"menu"]) {
            if (!NCLRCommitGameMenu(args[3], request[@"change"])) return 1;
            printf("%s\n", (NCLRGameMenuDirectory(args[3]) ?: @"").UTF8String);
            return 0;
        }
        if ([args[1] isEqual:@"export"]) {
            NSURL *url = NCLRCreateInstancePack(args[3], request[@"shared"], request[@"instance"],
                [request[@"compat"] boolValue], readMod, readMenu, &error);
            if (url) {
                NSFileManager *fm = NSFileManager.defaultManager;
                BOOL moved = [fm moveItemAtPath:url.path toPath:args[4] error:&error];
                [fm removeItemAtURL:url.URLByDeletingLastPathComponent error:NULL];
                if (moved) return 0;
            }
        } else {
            NSDictionary *result = NCLRStageInstancePack([NSURL fileURLWithPath:args[3]], args[4],
                @"native26.3", readMod, readMenu, &error);
            if (result) {
                if ([request[@"expectFallback"] boolValue] &&
                    ![result[@"menuNote"] containsString:@"备用背景"]) return 3;
                printf("%s\n", [result[@"profile"] UTF8String]);
                return 0;
            }
        }
        fprintf(stderr, "%s\n", error.localizedDescription.UTF8String ?: "no diagnostic");
        return 1;
    }
}
