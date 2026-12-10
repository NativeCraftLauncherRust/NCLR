#import "NCLRJavaDependencies.h"
#import "NCLRResourceDownloader.h"

static BOOL ValidDownload(id entry, NSString *host) {
    if (![entry isKindOfClass:NSDictionary.class]) return NO;
    id address = entry[@"url"];
    id sha1 = entry[@"sha1"];
    id size = entry[@"size"];
    NSURLComponents *url = [address isKindOfClass:NSString.class] ? [NSURLComponents componentsWithString:address] : nil;
    return [url.scheme isEqualToString:@"https"] && [url.host isEqualToString:host] &&
        !url.user && !url.password && !url.query && !url.fragment && !url.port &&
        [sha1 isKindOfClass:NSString.class] && NCLRIsResourceSHA1(sha1) &&
        [size isKindOfClass:NSNumber.class] && [size doubleValue] == [size unsignedIntValue] &&
        [size unsignedIntValue] > 0;
}

NSString *NCLRPrepareJavaDependencies(NSData *manifest, NSString *cache, NCLRPrepareJavaFile prepareFile) {
    NSString *invalid = @"当前安装包的 Java 依赖清单无效。";
    id json = manifest ? [NSJSONSerialization JSONObjectWithData:manifest options:0 error:NULL] : nil;
    if (![json isKindOfClass:NSDictionary.class] || ![json[@"game"] isEqual:@"26.3"]) return invalid;

    NSDictionary *client = json[@"client"];
    NSArray *libraries = json[@"libraries"];
    if (!ValidDownload(client, @"piston-data.mojang.com") ||
        ![libraries isKindOfClass:NSArray.class] || !libraries.count) return invalid;

    NSMutableDictionary *entries = [@{@"client.jar": client} mutableCopy];
    unsigned long long total = [client[@"size"] unsignedLongLongValue];
    NSCharacterSet *invalidPath = [[NSCharacterSet
        characterSetWithCharactersInString:@"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._+/-"] invertedSet];
    for (id library in libraries) {
        if (!ValidDownload(library, @"libraries.minecraft.net")) return invalid;
        id path = library[@"path"];
        if (![path isKindOfClass:NSString.class] || ![path hasSuffix:@".jar"] ||
            [path rangeOfCharacterFromSet:invalidPath].location != NSNotFound) return invalid;
        for (NSString *part in [path componentsSeparatedByString:@"/"]) {
            if (!part.length || [part isEqual:@"."] || [part isEqual:@".."]) return invalid;
        }
        NSString *destination = [@"libraries" stringByAppendingPathComponent:path];
        if (entries[destination]) return invalid;
        entries[destination] = library;
        total += [library[@"size"] unsignedLongLongValue];
    }

    unsigned long long ready = 0;
    for (NSString *relative in [entries.allKeys sortedArrayUsingSelector:@selector(compare:)]) {
        @autoreleasepool {
            NSDictionary *entry = entries[relative];
            unsigned long long size = [entry[@"size"] unsignedLongLongValue];
            NSString *error = nil;
            if (!prepareFile([cache stringByAppendingPathComponent:relative], entry,
                             (float)ready / total, (float)(ready + size) / total, &error)) {
                return [NSString stringWithFormat:@"无法准备 Java 依赖 %@。%@", relative.lastPathComponent, error ?: @""];
            }
            ready += size;
        }
    }
    return nil;
}
