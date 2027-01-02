#import "NCLRInstancePack.h"
#import "NCLRLocalLibrary.h"
#import <CommonCrypto/CommonDigest.h>
#include <zlib.h>
#include <sys/stat.h>

// Classic ZIP with UTF-8 names. HMods, shaders and resource packs are often
// already compressed. Store their bytes directly and deflate small text files.
static const NSUInteger kManifestLimit = 16 * 1024 * 1024;
static NSString *const kManifestName = @"nclr-pack.json";

static NSError *NCLRPackError(NSString *message) {
    return [NSError errorWithDomain:@"NCLRInstancePack" code:1
                            userInfo:@{NSLocalizedDescriptionKey: message ?: @"无法处理整合包"}];
}

static void NCLRPackSetError(NSError **error, NSString *message) {
    if (error) *error = NCLRPackError(message);
}

static void NCLRPackAppendU16(NSMutableData *data, uint16_t value) {
    uint8_t bytes[2] = {(uint8_t)(value & 0xff), (uint8_t)(value >> 8)};
    [data appendBytes:bytes length:sizeof(bytes)];
}

static void NCLRPackAppendU32(NSMutableData *data, uint32_t value) {
    uint8_t bytes[4] = {
        (uint8_t)(value & 0xff), (uint8_t)((value >> 8) & 0xff),
        (uint8_t)((value >> 16) & 0xff), (uint8_t)(value >> 24)
    };
    [data appendBytes:bytes length:sizeof(bytes)];
}

static uint16_t NCLRPackReadU16(const uint8_t *bytes) {
    return (uint16_t)bytes[0] | ((uint16_t)bytes[1] << 8);
}

static uint32_t NCLRPackReadU32(const uint8_t *bytes) {
    return (uint32_t)bytes[0] | ((uint32_t)bytes[1] << 8) |
        ((uint32_t)bytes[2] << 16) | ((uint32_t)bytes[3] << 24);
}

static BOOL NCLRPackSafePath(NSString *path) {
    if (![path isKindOfClass:NSString.class] || !path.length || path.length > 1024 ||
        [path containsString:@"\\"] || [path containsString:@":"] ||
        [path rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet].location != NSNotFound) return NO;
    for (NSString *part in [path componentsSeparatedByString:@"/"]) {
        if (!part.length || [part hasPrefix:@"."] || [part lengthOfBytesUsingEncoding:NSUTF8StringEncoding] > 255) return NO;
    }
    return YES;
}

static NSString *NCLRPackKey(NSString *path) {
    return path.precomposedStringWithCanonicalMapping.lowercaseString;
}

static NSString *NCLRPackDigest(CC_SHA256_CTX *context) {
    unsigned char digest[CC_SHA256_DIGEST_LENGTH];
    CC_SHA256_Final(digest, context);
    NSMutableString *result = [NSMutableString stringWithCapacity:sizeof(digest) * 2];
    for (NSUInteger i = 0; i < sizeof(digest); i++) [result appendFormat:@"%02x", digest[i]];
    return result;
}

static NSData *NCLRPackDeflate(NSData *input) {
    if (input.length < 64 || input.length > 1024 * 1024) return nil;
    z_stream stream = {0};
    if (deflateInit2(&stream, Z_DEFAULT_COMPRESSION, Z_DEFLATED, -MAX_WBITS, 8, Z_DEFAULT_STRATEGY) != Z_OK) return nil;
    NSMutableData *output = [NSMutableData dataWithLength:input.length];
    stream.next_in = (Bytef *)input.bytes;
    stream.avail_in = (uInt)input.length;
    stream.next_out = output.mutableBytes;
    stream.avail_out = (uInt)output.length;
    int status = deflate(&stream, Z_FINISH);
    deflateEnd(&stream);
    if (status != Z_STREAM_END || stream.total_out >= input.length) return nil;
    output.length = stream.total_out;
    return output;
}

// A file header and a directory record share all fields from version-needed
// through the filename length. Only the directory accumulates in memory.
static NSString *NCLRPackZipAppend(NSFileHandle *out, NSMutableData *directory,
                                    NSString *path, NSData *data, NSError **error) {
    unsigned long long offset;
    if (![out getOffset:&offset error:error]) return nil;
    NSData *name = [path dataUsingEncoding:NSUTF8StringEncoding];
    if (!NCLRPackSafePath(path) || !name.length || data.length >= UINT32_MAX) {
        NCLRPackSetError(error, @"文件名或大小不受支持。");
        return nil;
    }
    NSData *compressed = [@[@"hmod", @"zip", @"hshader", @"png"] containsObject:path.pathExtension.lowercaseString]
        ? nil : NCLRPackDeflate(data);
    NSData *payload = compressed ?: data;
    if (offset + payload.length + directory.length + 2 * name.length + 98 >= UINT32_MAX) {
        NCLRPackSetError(error, @"整合包太大，请减少一些资源后重试。");
        return nil;
    }
    CC_SHA256_CTX hash;
    CC_SHA256_Init(&hash);
    CC_SHA256_Update(&hash, data.bytes, (CC_LONG)data.length);
    NSMutableData *fields = [NSMutableData data];
    NCLRPackAppendU16(fields, 20);
    NCLRPackAppendU16(fields, 0x0800);
    NCLRPackAppendU16(fields, compressed ? 8 : 0);
    NCLRPackAppendU16(fields, 0);
    NCLRPackAppendU16(fields, 33); // 1980-01-01
    NCLRPackAppendU32(fields, (uint32_t)crc32(0, data.bytes, (uInt)data.length));
    NCLRPackAppendU32(fields, (uint32_t)payload.length);
    NCLRPackAppendU32(fields, (uint32_t)data.length);
    NCLRPackAppendU16(fields, (uint16_t)name.length);
    NCLRPackAppendU16(fields, 0);
    NSMutableData *header = [NSMutableData data];
    NCLRPackAppendU32(header, 0x04034b50);
    [header appendData:fields];
    [header appendData:name];
    if (![out writeData:header error:error] || ![out writeData:payload error:error]) return nil;
    NCLRPackAppendU32(directory, 0x02014b50);
    NCLRPackAppendU16(directory, 20);
    [directory appendData:fields];
    [directory increaseLengthBy:10]; // comment, disk and attributes
    NCLRPackAppendU32(directory, (uint32_t)offset);
    [directory appendData:name];
    return NCLRPackDigest(&hash);
}

static BOOL NCLRPackZipFinish(NSFileHandle *out, NSMutableData *directory, NSUInteger count, NSError **error) {
    unsigned long long offset;
    if (![out getOffset:&offset error:error]) return NO;
    uint32_t length = (uint32_t)directory.length;
    NCLRPackAppendU32(directory, 0x06054b50);
    NCLRPackAppendU32(directory, 0);
    NCLRPackAppendU16(directory, (uint16_t)count);
    NCLRPackAppendU16(directory, (uint16_t)count);
    NCLRPackAppendU32(directory, length);
    NCLRPackAppendU32(directory, (uint32_t)offset);
    NCLRPackAppendU16(directory, 0);
    return [out writeData:directory error:error];
}

// Index only regular files, and check both copies of each header before
// accepting any offsets. Directory names are created from the manifest.
static NSDictionary *NCLRPackZipIndex(NSData *archive, BOOL preview) {
    if (archive.length < 22 || archive.length >= UINT32_MAX) return nil;
    const uint8_t *bytes = archive.bytes;
    NSUInteger end = archive.length - 22;
    while (NCLRPackReadU32(bytes + end) != 0x06054b50 ||
           end + 22 + NCLRPackReadU16(bytes + end + 20) != archive.length) {
        if (end == 0 || archive.length - end >= 65557) return nil;
        --end;
    }
    NSUInteger count = NCLRPackReadU16(bytes + end + 10);
    NSUInteger start = NCLRPackReadU32(bytes + end + 16);
    if (!count || NCLRPackReadU32(bytes + end + 4) != 0 || count != NCLRPackReadU16(bytes + end + 8) ||
        start + NCLRPackReadU32(bytes + end + 12) != end || end - start > 32 * 1024 * 1024) return nil;
    NSMutableDictionary *index = [NSMutableDictionary dictionaryWithCapacity:preview ? 10 : count];
    NSUInteger cursor = start;
    uint64_t expanded = 0;
    for (NSUInteger i = 0; i < count; ++i) @autoreleasepool {
        if (cursor + 46 > end || NCLRPackReadU32(bytes + cursor) != 0x02014b50) return nil;
        const uint8_t *record = bytes + cursor;
        uint16_t flags = NCLRPackReadU16(record + 8);
        uint16_t method = NCLRPackReadU16(record + 10);
        uint32_t packed = NCLRPackReadU32(record + 20);
        uint32_t size = NCLRPackReadU32(record + 24);
        uint16_t length = NCLRPackReadU16(record + 28);
        NSUInteger local = NCLRPackReadU32(record + 42);
        uint16_t type = NCLRPackReadU16(record + 40) & S_IFMT;
        cursor += 46ULL + length + NCLRPackReadU16(record + 30) + NCLRPackReadU16(record + 32);
        // Preview ignores unrelated entries (including explicit ZIP directories).
        // Staging an instance still validates every entry.
        if (cursor > end) return nil;
        if (preview && (length > 64 || type == S_IFDIR || memchr(record + 46, '/', length))) continue;
        expanded += size;
        if (local + 30 + length > start || !length || length > 4096 ||
            (type && type != S_IFREG) || (flags & ~0x080e) || NCLRPackReadU16(record + 34) != 0 ||
            expanded >= UINT32_MAX || (method != 0 && method != 8) || (!method && packed != size)) return nil;
        const uint8_t *header = bytes + local;
        NSUInteger offset = local + 30 + length + NCLRPackReadU16(header + 28);
        if (offset + packed > start || NCLRPackReadU32(header) != 0x04034b50 ||
            NCLRPackReadU16(header + 6) != flags || NCLRPackReadU16(header + 8) != method ||
            NCLRPackReadU16(header + 26) != length || memcmp(header + 30, record + 46, length) ||
            (!(flags & 8) && memcmp(header + 14, record + 16, 12))) return nil;
        NSString *name = [[NSString alloc] initWithBytes:record + 46 length:length encoding:NSUTF8StringEncoding];
        if (!NCLRPackSafePath(name) || index[name]) return nil;
        index[name] = @{@"offset": @(offset), @"packed": @(packed), @"size": @(size),
                        @"method": @(method), @"crc": @(NCLRPackReadU32(record + 16))};
    }
    return cursor == end ? index : nil;
}

// Stream to a new staging file or the bounded JSON buffer. Even a forged
// declared size cannot cause an allocation the size of the expanded file.
static NSString *NCLRPackExtract(NSData *archive, NSDictionary *entry, NSOutputStream *out) {
    const uint8_t *input = (const uint8_t *)archive.bytes + [entry[@"offset"] unsignedIntegerValue];
    NSUInteger size = [entry[@"size"] unsignedIntegerValue];
    BOOL compressed = [entry[@"method"] unsignedIntValue] == 8;
    z_stream stream = {0};
    if (compressed && inflateInit2(&stream, -MAX_WBITS) != Z_OK) return nil;
    stream.next_in = (Bytef *)input;
    stream.avail_in = [entry[@"packed"] unsignedIntValue];
    CC_SHA256_CTX hash;
    CC_SHA256_Init(&hash);
    uLong crc = crc32(0, NULL, 0);
    NSUInteger written = 0;
    uint8_t buffer[65536];
    [out open];
    @try {
        if (out.streamStatus != NSStreamStatusOpen) return nil;
        for (;;) {
            const uint8_t *chunk;
            NSUInteger length;
            BOOL last;
            if (compressed) {
                stream.next_out = buffer;
                stream.avail_out = sizeof(buffer);
                int status = inflate(&stream, Z_NO_FLUSH);
                if (status != Z_OK && status != Z_STREAM_END) return nil;
                last = status == Z_STREAM_END;
                length = sizeof(buffer) - stream.avail_out;
                if (length > size - written || (last && stream.avail_in)) return nil;
                chunk = buffer;
            } else {
                chunk = input + written;
                length = MIN(sizeof(buffer), size - written);
                last = written + length == size;
            }
            crc = crc32(crc, chunk, (uInt)length);
            CC_SHA256_Update(&hash, chunk, (CC_LONG)length);
            for (NSUInteger pos = 0; pos < length;) {
                NSInteger n = [out write:chunk + pos maxLength:length - pos];
                if (n <= 0) return nil;
                pos += n;
            }
            written += length;
            if (last) break;
        }
        if (written != size || crc != [entry[@"crc"] unsignedIntValue]) return nil;
        return NCLRPackDigest(&hash);
    } @finally {
        if (compressed) inflateEnd(&stream);
        [out close];
    }
}

// Read only known metadata and artwork. Never extract a package to disk.
NSDictionary<NSString *, NSData *> *NCLRLibraryFiles(NSString *path, BOOL artworkOnly) {
    NSFileManager *fm = NSFileManager.defaultManager;
    NSDictionary *attributes = [fm attributesOfItemAtPath:path error:nil];
    BOOL folder = [attributes.fileType isEqual:NSFileTypeDirectory];
    if (!folder && (![attributes.fileType isEqual:NSFileTypeRegular] || attributes.fileSize > (512ULL << 20))) return @{};
    NSData *archive = folder ? nil : [NSData dataWithContentsOfFile:path options:NSDataReadingMappedAlways error:nil];
    NSDictionary *index = folder ? nil : NCLRPackZipIndex(archive, YES);
    if (!folder && !index) return @{};
    NSMutableDictionary *result = [NSMutableDictionary dictionary];
    for (NSString *name in @[@"horizon-mod.toml", @"horizon-shaders.toml", @"pack.mcmeta", @"fabric.mod.json",
                              @"icon.png", @"pack.png", @"icon.webp", @"preview.png", @"preview.jpg",
                              @"preview.webp", @"screenshot.png", @"screenshot.jpg", @"cover.webp", @"cover.jpg", @"cover.png"]) {
        if (result[@"preview"]) break;
        BOOL icon = [name hasPrefix:@"icon."] || [name isEqual:@"pack.png"];
        BOOL image = [@[@"png", @"jpg", @"webp"] containsObject:name.pathExtension];
        if (artworkOnly != (image && !icon)) continue;
        if (icon && result[@"icon"]) continue;
        NSUInteger limit = image ? (4 << 20) : (256 << 10);
        NSData *data = nil;
        if (folder) {
            NSString *child = [path stringByAppendingPathComponent:name];
            NSDictionary *item = [fm attributesOfItemAtPath:child error:nil];
            if (![item.fileType isEqual:NSFileTypeRegular] || item.fileSize > limit) continue;
            NSFileHandle *handle = [NSFileHandle fileHandleForReadingFromURL:[NSURL fileURLWithPath:child] error:nil];
            data = [handle readDataUpToLength:limit + 1 error:nil];
            [handle closeAndReturnError:nil];
        } else {
            NSDictionary *entry = index[name];
            if (!entry || [entry[@"size"] unsignedIntegerValue] > limit ||
                [entry[@"packed"] unsignedIntegerValue] > limit + 65536) continue;
            NSOutputStream *out = NSOutputStream.outputStreamToMemory;
            if (NCLRPackExtract(archive, entry, out)) data = [out propertyForKey:NSStreamDataWrittenToMemoryStreamKey];
        }
        if (data.length && data.length <= limit) result[icon ? @"icon" : image ? @"preview" : name] = data;
    }
    return result;
}

#pragma mark - Instance layout

static NSArray<NSString *> *NCLRPackOptions(void) {
    return @[@"options.txt", @"horizon-graphics.txt", @"horizon-extras.txt", @"horizon-controller.txt"];
}

static NSString *NCLRPackProfileFolder(NSString *profile) {
    if ([profile isEqual:@"native26.3"]) return @"";
    if ([profile isEqual:@"fabric26.3"]) return @"mods-java/26.3";
    if ([profile isEqual:@"fabric1.21.1"]) return @"mods-java/1.21.1";
    return nil;
}

// The path is the only routing information. A manifest cannot supply an
// arbitrary destination, including the instance owner marker or shared links.
static NSString *NCLRPackDestination(NSString *path, NSString *folder, BOOL compatibility) {
    NSArray<NSString *> *parts = [path componentsSeparatedByString:@"/"];
    if ([path isEqual:@"icon.png"]) return path;
    if (parts.count >= 2 && [@[@"resourcepacks", @"shaderpacks", @"config"] containsObject:parts[0]]) return path;
    if (parts.count == 2 && [parts[0] isEqual:@"settings"]) {
        if ([NCLRPackOptions() containsObject:parts[1]]) return parts[1];
        if ([parts[1] isEqual:@"horizon-mods.txt"]) return [folder stringByAppendingPathComponent:parts[1]];
        if ((folder.length || compatibility) && [parts[1] isEqual:@"choices.json"]) {
            return [(folder.length ? folder : @"mods-java") stringByAppendingPathComponent:@"semantic/choices.json"];
        }
    }
    if (compatibility && parts.count == 3 && [parts[0] isEqual:@"settings"]) {
        NSString *other = NCLRPackProfileFolder(parts[1]);
        if (!other) return nil;
        if ([parts[2] isEqual:@"horizon-mods.txt"]) return [other stringByAppendingPathComponent:parts[2]];
        if (other.length && [parts[2] isEqual:@"choices.json"]) {
            return [other stringByAppendingPathComponent:@"semantic/choices.json"];
        }
    }
    if (![parts[0] isEqual:@"mods"] || ![path.pathExtension.lowercaseString isEqual:@"hmod"]) return nil;
    if (parts.count == 3 && [parts[1] isEqual:@"native"]) {
        return [@"horizon-mods" stringByAppendingPathComponent:parts[2]];
    }
    if (parts.count == 3 && [parts[1] isEqual:@"converted"] && (folder.length || compatibility)) {
        return [(folder.length ? folder : @"mods-java") stringByAppendingPathComponent:parts[2]];
    }
    if (compatibility && parts.count == 4 && [parts[1] isEqual:@"converted"] &&
        [@[@"26.3", @"1.21.1"] containsObject:parts[2]]) {
        return [[@"mods-java" stringByAppendingPathComponent:parts[2]] stringByAppendingPathComponent:parts[3]];
    }
    return nil;
}

static BOOL NCLRPackModIsSuitable(NSDictionary *info, BOOL converted, NSString *folder) {
    return [info[@"id"] isKindOfClass:NSString.class] && [info[@"id"] length] &&
        ![info[@"versionMismatch"] boolValue] && [info[@"jarProfile"] boolValue] == converted &&
        (!converted || (folder.length && [info[@"jarVersion"] isEqual:folder.lastPathComponent]));
}

static BOOL NCLRPackMissing(NSError *error) {
    return [error.domain isEqual:NSCocoaErrorDomain] &&
        (error.code == NSFileReadNoSuchFileError || error.code == NSFileNoSuchFileError);
}

// Only the two explicitly chosen roots may supply shared resources. Never
// follow a file or directory link encountered below them.
static BOOL NCLRPackWalk(NSString *root, NSString *relative, BOOL recursive,
                         BOOL (^visit)(NSString *file, NSString *relative), NSError **error) {
    NSFileManager *manager = NSFileManager.defaultManager;
    NSString *path = [root stringByAppendingPathComponent:relative];
    NSError *problem = nil;
    NSDictionary *attributes = [manager attributesOfItemAtPath:path error:&problem];
    if (!attributes && NCLRPackMissing(problem)) return YES;
    if (![attributes[NSFileType] isEqual:NSFileTypeDirectory]) {
        NCLRPackSetError(error, [NSString stringWithFormat:@"无法读取「%@」文件夹。", relative]);
        return NO;
    }
    NSArray *names = [manager contentsOfDirectoryAtPath:path error:error];
    if (!names) return NO;
    for (NSString *name in [names sortedArrayUsingSelector:@selector(compare:)]) {
        if ([name hasPrefix:@"."] || [name isEqual:@"__MACOSX"]) continue;
        NSString *file = [path stringByAppendingPathComponent:name];
        NSString *child = [relative stringByAppendingPathComponent:name];
        NSDictionary *item = [manager attributesOfItemAtPath:file error:error];
        if (!item) return NO;
        if ([item[NSFileType] isEqual:NSFileTypeRegular]) {
            if (!visit(file, child)) return NO;
        } else if (recursive && [item[NSFileType] isEqual:NSFileTypeDirectory]) {
            if (!NCLRPackWalk(root, child, recursive, visit, error)) return NO;
        }
    }
    return YES;
}

static BOOL NCLRPackCollectMods(NSMutableDictionary *sources, NSString *home, NSString *folder,
                                BOOL compatibility, NCLRPackModReader readMod, NSError **error) {
    NSMutableArray *folders = [NSMutableArray arrayWithObject:@"horizon-mods"];
    if (folder.length) [folders addObject:folder];
    if (compatibility) {
        for (NSString *other in @[@"mods-java/26.3", @"mods-java/1.21.1"]) {
            if (![other isEqual:folder]) [folders addObject:other];
        }
    }
    if (compatibility || [folder isEqual:@"mods-java/26.3"]) [folders addObject:@"mods-java"];
    if (folders.count > 1 && [NSFileManager.defaultManager destinationOfSymbolicLinkAtPath:
        [home stringByAppendingPathComponent:@"mods-java"] error:nil]) {
        NCLRPackSetError(error, @"无法读取模组文件夹。");
        return NO;
    }
    NSMutableSet *used = [NSMutableSet set];
    for (NSString *dir in folders) {
        BOOL java = [dir hasPrefix:@"mods-java"];
        // Flat imports predate profile folders and belong to 26.3, even if
        // the current instance has since switched to a different version.
        NSString *sourceFolder = [dir isEqual:@"mods-java"] ? @"mods-java/26.3" : dir;
        BOOL inactive = java && ![sourceFolder isEqual:folder];
        __block NSString *incompatible = nil;
        BOOL ok = NCLRPackWalk(home, dir, NO, ^BOOL(NSString *file, __unused NSString *relative) {
            if (![file.pathExtension.lowercaseString isEqual:@"hmod"]) return YES;
            NSDictionary *info = readMod(file);
            // In compatibility mode an unreadable manifest falls back to the
            // folder where the user put the file. Never drop it on a mismatch.
            BOOL converted = info[@"jarProfile"] ? [info[@"jarProfile"] boolValue] : java;
            if (!compatibility && !NCLRPackModIsSuitable(info, converted, folder)) {
                incompatible = [NSString stringWithFormat:@"「%@」可能不兼容，请开启兼容模式再导出。", file.lastPathComponent];
                return NO;
            }
            NSString *prefix = converted ? @"mods/converted" : @"mods/native";
            if (inactive && converted) prefix = [prefix stringByAppendingPathComponent:sourceFolder.lastPathComponent];
            NSString *name = file.lastPathComponent;
            NSString *path = [prefix stringByAppendingPathComponent:name];
            for (NSUInteger suffix = 2; [used containsObject:NCLRPackKey(path)]; ++suffix) {
                NSString *alternate = [NSString stringWithFormat:@"%@ (%lu).hmod",
                    name.stringByDeletingPathExtension, (unsigned long)suffix];
                path = [prefix stringByAppendingPathComponent:alternate];
            }
            [used addObject:NCLRPackKey(path)];
            sources[path] = file;
            return YES;
        }, error);
        if (incompatible) NCLRPackSetError(error, incompatible);
        if (!ok) return NO;
    }
    return YES;
}

static BOOL NCLRPackAddOptional(NSMutableDictionary *sources, NSString *root, NSString *relative,
                                NSString *path, NSError **error) {
    NSString *file = root;
    NSString *target = [root stringByAppendingPathComponent:relative];
    for (NSString *part in relative.pathComponents) {
        file = [file stringByAppendingPathComponent:part];
        NSError *problem = nil;
        NSDictionary *attributes = [NSFileManager.defaultManager attributesOfItemAtPath:file error:&problem];
        if (!attributes && NCLRPackMissing(problem)) return YES;
        NSString *type = [file isEqual:target] ? NSFileTypeRegular : NSFileTypeDirectory;
        if (![attributes[NSFileType] isEqual:type]) {
            NCLRPackSetError(error, [NSString stringWithFormat:@"无法读取「%@」。", part]);
            return NO;
        }
    }
    sources[path] = file;
    return YES;
}

// A resource-only share replaces just the pack order and selected shader.
// A full settings share uses the shared copy, with the same first-use fallback
// as beginSharedGameSettings. Never materialize a session in the source home.
static BOOL NCLRPackCollectOptions(NSMutableDictionary *sources, NSString *home, NSString *shared,
                                   NSDictionary *instance, NSError **error) {
    BOOL full = [instance[@"useSharedGameSettings"] boolValue];
    BOOL initial = full && ![NSUserDefaults.standardUserDefaults boolForKey:@"NCLRSharedGameSettingsInitialized"];
    NSDictionary *fields = @{@"options.txt": @[@"resourcePacks", @"incompatibleResourcePacks"],
                             @"horizon-graphics.txt": @[@"pickedShaderPack"]};
    for (NSString *name in NCLRPackOptions()) {
        NSString *path = [@"settings" stringByAppendingPathComponent:name];
        NSArray *keys = fields[name];
        if (!full || initial) {
            if (!NCLRPackAddOptional(sources, home, name, path, error)) return NO;
        }
        if (!full && (!keys || ![instance[@"useSharedResources"] boolValue])) continue;
        NSMutableDictionary *global = [NSMutableDictionary dictionary];
        if (!NCLRPackAddOptional(global, shared, name, path, error)) return NO;
        if (full && (!initial || !keys || !sources[path])) {
            if (global[path]) sources[path] = global[path];
            continue;
        }
        if (!global[path] && (initial || !sources[path])) continue;
        NSString *local = sources[path] ? [NSString stringWithContentsOfFile:sources[path] encoding:NSUTF8StringEncoding error:error] : @"";
        NSString *common = global[path] ? [NSString stringWithContentsOfFile:global[path] encoding:NSUTF8StringEncoding error:error] : @"";
        if (!local || !common) return NO;
        NSMutableArray *lines = [NSMutableArray array];
        for (NSString *line in [local componentsSeparatedByString:@"\n"]) {
            if (line.length && ![keys containsObject:[line componentsSeparatedByString:@":"].firstObject]) [lines addObject:line];
        }
        BOOL onlyPacks = YES;
        for (NSString *line in [common componentsSeparatedByString:@"\n"]) {
            if (!line.length) continue;
            if ([keys containsObject:[line componentsSeparatedByString:@":"].firstObject]) [lines addObject:line];
            else onlyPacks = NO;
        }
        sources[path] = initial && !onlyPacks ? global[path] : [[lines componentsJoinedByString:@"\n"] dataUsingEncoding:NSUTF8StringEncoding];
    }
    return YES;
}

#pragma mark - Optional background index (pack format 1)

// Both on export and after extraction, derive the index from the engine's
// validated documents. The archive never supplies paths to open or install.
// Full layer properties and variables live in the original configuration files.
static NSDictionary *NCLRPackBackgroundIndex(NSString *folder, NSDictionary *menu, NSArray *files,
                                              NSMutableSet *optionalImages) {
    if (!menu[@"state"]) return nil;
    NSString *root = [@"config/" stringByAppendingString:folder.lastPathComponent];
    NSMutableArray *configs = [NSMutableArray array];
    for (NSString *name in menu[@"files"]) {
        if (![name hasPrefix:@"assets/"]) [configs addObject:name];
    }
    NSMutableDictionary *layouts = [NSMutableDictionary dictionary];
    NSMutableSet *images = [NSMutableSet set], *required = [NSMutableSet set];
    for (NSString *profile in @[@"native", @"fabric"]) {
        BOOL fabric = [profile isEqual:@"fabric"];
        NSDictionary *doc = menu[fabric ? @"fabricDocument" : @"document"];
        NSMutableDictionary *pages = [NSMutableDictionary dictionary];
        for (NSDictionary *page in doc[@"pages"]) {
            NSMutableArray *layers = [NSMutableArray array];
            for (NSDictionary *item in page[@"items"]) {
                NSDictionary *props = item[@"props"];
                NSString *image = props[@"image"];
                NSArray *frames = item[@"frames"];
                BOOL panorama = [item[@"kind"] isEqual:@"panorama"];
                BOOL background = panorama || [item[@"kind"] isEqual:@"background"];
                for (NSString *key in @[@"hover", @"pressed", @"sound"]) {
                    if ([props[key] length]) [required addObject:props[key]];
                }
                NSMutableSet *references = background ? images : required;
                if (image.length) [references addObject:image];
                [references addObjectsFromArray:frames];
                if (!background) continue;
                BOOL cube = panorama && frames.count == 6;
                NSMutableDictionary *layer = [@{@"id": item[@"id"],
                    @"kind": cube ? @"cubemap" : item[@"kind"]} mutableCopy];
                if (frames.count) layer[cube ? @"faces" : @"frames"] = frames;
                for (NSString *key in @[@"image", @"tile", @"color", @"opacity", @"hidden", @"condition"]) {
                    if ([props[key] length]) layer[key] = props[key];
                }
                [layers addObject:layer];
            }
            if (layers.count) pages[page[@"id"]] = layers;
        }
        NSString *source = fabric ? @"customization/studio-fabric.json" : @"customization/studio.json";
        if (![configs containsObject:source]) source = fabric ? @"derived" : @"fancymenu";
        layouts[profile] = @{@"version": doc[@"version"], @"source": source, @"pages": pages};
    }
    if (!images.count) return nil;
    NSMutableDictionary *resources = [NSMutableDictionary dictionary];
    for (NSString *name in images) {
        resources[name] = NSNull.null;
        if (![required containsObject:name] &&
            [@[@"png", @"jpg", @"jpeg", @"gif", @"apng"] containsObject:name.pathExtension.lowercaseString]) {
            [optionalImages addObject:[root stringByAppendingPathComponent:name]];
        }
    }
    NSString *prefix = [root stringByAppendingString:@"/"];
    for (NSDictionary *record in files) {
        NSString *path = record[@"path"];
        if (![path hasPrefix:prefix]) continue;
        NSString *name = [path substringFromIndex:prefix.length];
        if ([images containsObject:name]) {
            resources[name] = @{@"size": record[@"size"], @"sha256": record[@"sha256"]};
        }
    }
    return @{@"version": @1, @"root": root, @"enabled": menu[@"state"][@"enabled"],
             @"faceOrder": @[@"right", @"left", @"up", @"down", @"front", @"back"],
             @"configFiles": configs, @"layouts": layouts, @"resources": resources};
}

static BOOL NCLRPackWrite(NSFileHandle *out, NSDictionary *sources, NSMutableDictionary *manifest,
                          NSString *menuFolder, NSDictionary *menu, NSError **error) {
    NSMutableArray *files = [NSMutableArray array];
    NSMutableData *directory = [NSMutableData data];
    NSMutableSet *used = [NSMutableSet set];
    uint64_t total = 0;
    for (NSString *path in [sources.allKeys sortedArrayUsingSelector:@selector(compare:)]) {
        NSString *key = NCLRPackKey(path);
        if ([used containsObject:key]) {
            NCLRPackSetError(error, @"存在同名文件，请改名后再导出。");
            return NO;
        }
        [used addObject:key];
        NSError *problem = nil;
        NSString *digest = nil;
        NSUInteger length = 0;
        @autoreleasepool {
            id source = sources[path];
            NSData *data = [source isKindOfClass:NSData.class] ? source :
                [NSData dataWithContentsOfFile:source options:NSDataReadingMappedAlways | NSDataReadingUncached error:&problem];
            length = data.length;
            total += length;
            if (total >= UINT32_MAX || files.count >= UINT16_MAX - 1) {
                problem = NCLRPackError(@"整合包太大，请减少一些资源后重试。");
            } else if (data) {
                digest = NCLRPackZipAppend(out, directory, path, data, &problem);
            }
        }
        if (!digest) {
            if (error) *error = problem;
            return NO;
        }
        [files addObject:@{@"path": path, @"size": @(length), @"sha256": digest}];
    }
    manifest[@"files"] = files;
    NSDictionary *backgrounds = NCLRPackBackgroundIndex(menuFolder, menu, files, nil);
    if (backgrounds) manifest[@"menuBackgrounds"] = backgrounds;
    NSData *json = [NSJSONSerialization dataWithJSONObject:manifest options:NSJSONWritingSortedKeys error:error];
    if (!json) return NO;
    if (json.length > kManifestLimit || total + json.length >= UINT32_MAX) {
        NCLRPackSetError(error, @"整合包太大，请减少一些资源后重试。");
        return NO;
    }
    return NCLRPackZipAppend(out, directory, kManifestName, json, error) &&
           NCLRPackZipFinish(out, directory, files.count + 1, error);
}

NSURL *NCLRCreateInstancePack(NSString *home, NSString *sharedHome, NSDictionary *instance,
                              BOOL compatibility, NCLRPackModReader readMod, NCLRPackMenuReader readMenu, NSError **error) {
    NSString *name = instance[@"name"];
    NSString *profile = [instance[@"loader"] isEqual:@"Fabric"] ?
        [@"fabric" stringByAppendingString:instance[@"gameVersion"]] : @"native26.3";
    NSString *folder = NCLRPackProfileFolder(profile);
    if (!folder || !name.length || ![name isEqual:name.lastPathComponent]) {
        NCLRPackSetError(error, @"无法读取这个实例。");
        return nil;
    }
    NSMutableDictionary *sources = [NSMutableDictionary dictionary];
    if (!NCLRPackCollectMods(sources, home, folder, compatibility, readMod, error)) return nil;
    NSString *menuFolder = NCLRGameMenuDirectory(home);
    NSDictionary *menu = menuFolder ? readMenu(menuFolder) : nil;
    NSMutableSet *menuFiles = [NSMutableSet set];
    if (menuFolder) {
        if (!menu[@"state"] || ![menu[@"files"] count]) {
            NCLRPackSetError(error, @"菜单无法读取，请更换或移除菜单后再导出。");
            return nil;
        }
        for (NSString *name in menu[@"files"]) {
            [menuFiles addObject:[NSString stringWithFormat:@"config/%@/%@", menuFolder.lastPathComponent, name]];
        }
    }
    NSString *resources = [instance[@"useSharedResources"] boolValue] ? sharedHome : home;
    for (NSString *dir in @[@"resourcepacks", @"shaderpacks", @"config"]) {
        NSString *base = [dir isEqual:@"config"] ? home : resources;
        if (!NCLRPackWalk(base, dir, YES, ^BOOL(NSString *file, NSString *relative) {
            NSString *key = relative.lowercaseString;
            if (([key hasPrefix:@"config/nclr-menu/"] || [key hasPrefix:@"config/fancymenu/"]) &&
                ![menuFiles containsObject:relative]) return YES;
            sources[relative] = file;
            return YES;
        }, error)) return nil;
    }
    if (![menuFiles isSubsetOfSet:[NSSet setWithArray:sources.allKeys]]) {
        NCLRPackSetError(error, @"导出期间菜单文件发生变化，请重试。");
        return nil;
    }
    if (!NCLRPackCollectOptions(sources, home, sharedHome, instance, error) ||
        !NCLRPackAddOptional(sources, home, @"icon.png", @"icon.png", error)) return nil;
    for (NSString *key in @[@"native26.3", @"fabric26.3", @"fabric1.21.1"]) {
        BOOL current = [key isEqual:profile];
        if (!current && !compatibility) continue;
        NSString *base = NCLRPackProfileFolder(key);
        NSString *prefix = current ? @"settings" : [@"settings" stringByAppendingPathComponent:key];
        if (!NCLRPackAddOptional(sources, home, [base stringByAppendingPathComponent:@"horizon-mods.txt"],
                                 [prefix stringByAppendingPathComponent:@"horizon-mods.txt"], error) ||
            (base.length && !NCLRPackAddOptional(sources, home, [base stringByAppendingPathComponent:@"semantic/choices.json"],
                                                  [prefix stringByAppendingPathComponent:@"choices.json"], error))) return nil;
    }
    NSMutableDictionary *manifest = [@{@"format": @1, @"name": name, @"profile": profile,
        @"compatibilityMode": @(compatibility), @"allLocal": @YES} mutableCopy];
    NSFileManager *manager = NSFileManager.defaultManager;
    NSString *temporary = [NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString];
    if (![manager createDirectoryAtPath:temporary withIntermediateDirectories:NO attributes:nil error:error]) return nil;
    NSURL *url = [NSURL fileURLWithPath:[temporary stringByAppendingPathComponent:
        [name stringByAppendingString:@".nclrpack"]]];
    if ([manager createFileAtPath:url.path contents:nil attributes:nil]) {
        NSFileHandle *out = [NSFileHandle fileHandleForWritingToURL:url error:error];
        BOOL ok = out && NCLRPackWrite(out, sources, manifest, menuFolder, menu, error);
        if ([out closeAndReturnError:ok ? error : NULL] && ok) return url;
    }
    [manager removeItemAtPath:temporary error:nil];
    return nil;
}

#pragma mark - Staged import

static BOOL NCLRPackBool(id value) {
    return [value isKindOfClass:NSNumber.class] && CFGetTypeID((__bridge CFTypeRef)value) == CFBooleanGetTypeID();
}

static BOOL NCLRPackImageRecord(NSDictionary *record) {
    if (![record isKindOfClass:NSDictionary.class]) return NO;
    NSNumber *size = record[@"size"];
    NSString *digest = record[@"sha256"];
    return [size isKindOfClass:NSNumber.class] && !NCLRPackBool(size) &&
        [size isEqual:@(size.unsignedIntegerValue)] && size.unsignedIntegerValue <= 16 * 1024 * 1024 &&
        [digest isKindOfClass:NSString.class] && digest.length == 64 &&
        [digest rangeOfCharacterFromSet:
            [NSCharacterSet characterSetWithCharactersInString:@"0123456789abcdef"].invertedSet].location == NSNotFound;
}

// A repacker may drop the file and its global record together. Only accept
// stale metadata for missing, exclusively decorative images from the layout.
static BOOL NCLRPackMatchesBackgrounds(NSDictionary *actual, NSDictionary *declared, NSSet *optional) {
    if (!actual || ![declared[@"resources"] isKindOfClass:NSDictionary.class] ||
        !NCLRPackBool(declared[@"enabled"])) return NO;
    NSMutableDictionary *resources = [declared[@"resources"] mutableCopy];
    for (NSString *name in actual[@"resources"]) {
        if (actual[@"resources"][name] != NSNull.null || resources[name] == NSNull.null) continue;
        if (![optional containsObject:[actual[@"root"] stringByAppendingPathComponent:name]] ||
            !NCLRPackImageRecord(resources[name]) || [resources[name] count] != 2) return NO;
        resources[name] = NSNull.null;
    }
    NSMutableDictionary *normalized = [declared mutableCopy];
    normalized[@"resources"] = resources;
    return [actual isEqual:normalized];
}

static BOOL NCLRUnpackFiles(NSData *archive, NSDictionary *index, NSArray *files, NSString *stage,
                             NSString *folder, BOOL compatibility, NCLRPackModReader readMod,
                             NSMutableSet *absent, NSError **error) {
    NSFileManager *manager = NSFileManager.defaultManager;
    NSMutableSet *remaining = [NSMutableSet setWithArray:index.allKeys];
    [remaining removeObject:kManifestName];
    NSMutableSet *targets = [NSMutableSet set];
    for (NSDictionary *record in files) {
        if (![record isKindOfClass:NSDictionary.class]) return NO;
        NSString *path = record[@"path"];
        if (!NCLRPackSafePath(path) || (index[path] && ![remaining containsObject:path])) return NO;
        [remaining removeObject:path];
        NSString *relative = NCLRPackDestination(path, folder, compatibility);
        if (!relative || !NCLRPackSafePath(relative) || [targets containsObject:NCLRPackKey(relative)]) return NO;
        [targets addObject:NCLRPackKey(relative)];
        NSDictionary *entry = index[path];
        if (NCLRPackBool(record[@"size"]) || ![record[@"size"] isKindOfClass:NSNumber.class] ||
            ![record[@"sha256"] isKindOfClass:NSString.class]) return NO;
        if (!entry) {
            // Provisional only. Verify against the extracted layouts before committing.
            if (!absent || absent.count >= 256 || !NCLRPackImageRecord(record) ||
                !([path hasPrefix:@"config/nclr-menu/assets/"] || [path hasPrefix:@"config/fancymenu/assets/"])) return NO;
            [absent addObject:path];
            continue;
        }
        if (![entry[@"size"] isEqual:record[@"size"]]) return NO;
        NSString *target = [stage stringByAppendingPathComponent:relative];
        if (![manager createDirectoryAtPath:target.stringByDeletingLastPathComponent
               withIntermediateDirectories:YES attributes:nil error:error] ||
            [manager attributesOfItemAtPath:target error:nil]) return NO;
        NSError *writeError = nil;
        BOOL valid;
        @autoreleasepool {
            NSOutputStream *out = [NSOutputStream outputStreamToFileAtPath:target append:NO];
            valid = [NCLRPackExtract(archive, entry, out) isEqual:record[@"sha256"]];
            if (!valid) writeError = out.streamError;
        }
        if (!valid) {
            if (error) *error = writeError;
            return NO;
        }
        if (!compatibility && [path hasPrefix:@"mods/"] &&
            !NCLRPackModIsSuitable(readMod(target), [path hasPrefix:@"mods/converted/"], folder)) {
            NCLRPackSetError(error, [NSString stringWithFormat:@"「%@」与这个实例不兼容。", path.lastPathComponent]);
            return NO;
        }
    }
    return !remaining.count;
}

NSDictionary *NCLRStageInstancePack(NSURL *url, NSString *stage, NSString *fallbackProfile,
                                    NCLRPackModReader readMod, NCLRPackMenuReader readMenu, NSError **error) {
    NSFileManager *manager = NSFileManager.defaultManager;
    NSDictionary *attributes = [manager attributesOfItemAtPath:url.path error:error];
    if (![attributes[NSFileType] isEqual:NSFileTypeRegular] ||
        [attributes[NSFileSize] unsignedLongLongValue] >= UINT32_MAX) {
        NCLRPackSetError(error, @"无法读取这个整合包。");
        return nil;
    }
    NSData *archive = [NSData dataWithContentsOfURL:url options:NSDataReadingMappedAlways | NSDataReadingUncached error:error];
    if (!archive) return nil;
    NSDictionary *index = NCLRPackZipIndex(archive, NO);
    NSDictionary *info = index[kManifestName];
    NSOutputStream *buffer = [NSOutputStream outputStreamToMemory];
    if (!info || [info[@"size"] unsignedIntegerValue] > kManifestLimit || !NCLRPackExtract(archive, info, buffer)) {
        NCLRPackSetError(error, @"请选择完整的 NCLR 整合包。");
        return nil;
    }
    NSData *json = [buffer propertyForKey:NSStreamDataWrittenToMemoryStreamKey];
    NSDictionary *manifest = json ? [NSJSONSerialization JSONObjectWithData:json options:0 error:nil] : nil;
    if (![manifest isKindOfClass:NSDictionary.class] || NCLRPackBool(manifest[@"format"]) ||
        ![@1 isEqual:manifest[@"format"]] ||
        !NCLRPackBool(manifest[@"compatibilityMode"]) || !NCLRPackBool(manifest[@"allLocal"]) ||
        ![manifest[@"allLocal"] boolValue] || ![manifest[@"files"] isKindOfClass:NSArray.class] ||
        ![manifest[@"name"] isKindOfClass:NSString.class]) {
        NCLRPackSetError(error, @"整合包不完整或版本不受支持。");
        return nil;
    }
    NSDictionary *backgrounds = manifest[@"menuBackgrounds"];
    if (backgrounds && (![backgrounds isKindOfClass:NSDictionary.class] ||
        ![backgrounds[@"version"] isKindOfClass:NSNumber.class] || NCLRPackBool(backgrounds[@"version"]) ||
        [backgrounds[@"version"] integerValue] < 1 ||
        ![backgrounds[@"version"] isEqual:@([backgrounds[@"version"] integerValue])])) {
        NCLRPackSetError(error, @"整合包背景清单无效。");
        return nil;
    }
    // Legacy and future packs retain the original strict file contract.
    BOOL known = [backgrounds[@"version"] isEqual:@1];
    NSMutableSet *absent = known ? [NSMutableSet set] : nil;
    if ([manifest[@"files"] count] + 1 < index.count ||
        [manifest[@"files"] count] + 1 > index.count + (known ? 256 : 0)) {
        NCLRPackSetError(error, @"整合包文件清单不完整。");
        return nil;
    }
    BOOL compatibility = [manifest[@"compatibilityMode"] boolValue];
    NSString *profile = manifest[@"profile"];
    NSString *folder = NCLRPackProfileFolder(profile);
    if (!folder && compatibility) {
        profile = fallbackProfile;
        folder = NCLRPackProfileFolder(profile);
    }
    if (!folder) {
        NCLRPackSetError(error, @"这个整合包需要其他游戏版本。");
        return nil;
    }
    if (![manager createDirectoryAtPath:stage withIntermediateDirectories:NO attributes:nil error:error]) return nil;
    NSError *problem = nil;
    BOOL valid = NCLRUnpackFiles(archive, index, manifest[@"files"], stage, folder, compatibility, readMod, absent, &problem);
    NSString *menuFolder = valid ? NCLRGameMenuDirectory(stage) : nil;
    NSDictionary *menu = menuFolder ? readMenu(menuFolder) : nil;
    NSString *note = nil;
    if (valid && known) {
        NSMutableSet *optional = [NSMutableSet set];
        NSDictionary *actual = NCLRPackBackgroundIndex(menuFolder, menu, manifest[@"files"], optional);
        valid = NCLRPackMatchesBackgrounds(actual, backgrounds, optional) && [absent isSubsetOfSet:optional];
        NSSet *available = [NSSet setWithArray:menu[@"files"] ?: @[]];
        for (NSString *name in actual[@"resources"]) {
            if (![available containsObject:name]) {
                note = @"部分菜单背景资源缺失或无法读取，显示时将使用备用背景。";
                break;
            }
        }
    }
    if (!valid) {
        [manager removeItemAtPath:stage error:nil];
        if (error) *error = problem ?: NCLRPackError(@"整合包已损坏，请重新获取。");
        return nil;
    }
    if (menuFolder && !note) {
        if (!menu[@"state"]) note = @"自定义菜单无法加载，已恢复默认菜单。";
        else if ([menu[@"partial"] boolValue]) note = @"部分菜单效果暂不支持，已使用兼容显示。";
    }
    NSMutableDictionary *result = [@{@"name": manifest[@"name"], @"profile": profile} mutableCopy];
    if (note) result[@"menuNote"] = note;
    return result;
}

static BOOL NCLRMenuRealDirectory(NSString *path) {
    NSFileManager *files = NSFileManager.defaultManager;
    if ([files destinationOfSymbolicLinkAtPath:path error:NULL]) return NO;
    return [[files attributesOfItemAtPath:path error:NULL][NSFileType]
            isEqual:NSFileTypeDirectory];
}

NSString *NCLRGameMenuDirectory(NSString *home) {
    NSString *config = [home stringByAppendingPathComponent:@"config"];
    if (!NCLRMenuRealDirectory(home) || !NCLRMenuRealDirectory(config)) return nil;
    NSString *current = [config stringByAppendingPathComponent:@"nclr-menu"];
    NSFileManager *fm = NSFileManager.defaultManager;
    if ([fm attributesOfItemAtPath:current error:NULL]) return NCLRMenuRealDirectory(current) ? current : nil;
    // A raw PC configuration can coexist with a managed replacement. Removing
    // the replacement must not silently reactivate the old PC configuration.
    if ([fm fileExistsAtPath:[config stringByAppendingPathComponent:@".nclr-menu-removed"]]) return nil;
    NSString *legacy = [config stringByAppendingPathComponent:@"fancymenu"];
    return NCLRMenuRealDirectory(legacy) &&
        NCLRMenuRealDirectory([legacy stringByAppendingPathComponent:@"customization"]) ? legacy : nil;
}

BOOL NCLRCommitGameMenu(NSString *home, NSDictionary *change) {
    if (!change.count) return YES;
    NSFileManager *fm = NSFileManager.defaultManager;
    NSString *config = [home stringByAppendingPathComponent:@"config"];
    if (!NCLRMenuRealDirectory(home)) return NO;
    if (![fm attributesOfItemAtPath:config error:NULL] &&
        ![fm createDirectoryAtPath:config withIntermediateDirectories:NO attributes:nil error:NULL]) return NO;
    if (!NCLRMenuRealDirectory(config)) return NO;
    NSString *current = [config stringByAppendingPathComponent:@"nclr-menu"];
    if ([fm attributesOfItemAtPath:current error:NULL] && !NCLRMenuRealDirectory(current)) return NO;
    if ([change[@"remove"] boolValue]) {
        if (NCLRMenuRealDirectory([config stringByAppendingPathComponent:@"fancymenu"]) &&
            ![[NSData data] writeToFile:[config stringByAppendingPathComponent:@".nclr-menu-removed"] atomically:YES]) return NO;
        if (!NCLRMenuRealDirectory(current)) return YES;
        NSString *trash = [config stringByAppendingPathComponent:
            [@".menu-" stringByAppendingString:NSUUID.UUID.UUIDString]];
        if (![fm moveItemAtPath:current toPath:trash error:NULL]) return NO;
        [fm removeItemAtPath:trash error:NULL];
        return YES;
    }
    NSDictionary *state = change[@"state"];
    if (![state isKindOfClass:NSDictionary.class] || ![state[@"format"] isEqual:@1] ||
        !NCLRPackBool(state[@"enabled"])) return NO;
    NSData *data = [NSJSONSerialization dataWithJSONObject:state options:0 error:NULL];
    NSString *draft = change[@"staged"];
    if (!data || data.length > 128 * 1024) return NO;
    if (!draft.length) {
        NSString *folder = NCLRGameMenuDirectory(home);
        return folder && [data writeToFile:[folder stringByAppendingPathComponent:@"menu.json"] atomically:YES];
    }
    if (![draft.stringByDeletingLastPathComponent.stringByStandardizingPath isEqual:NSTemporaryDirectory().stringByStandardizingPath] ||
        ![draft.lastPathComponent hasPrefix:@"NCLRMenu-"] || !NCLRMenuRealDirectory(draft) ||
        !NCLRMenuRealDirectory([draft stringByAppendingPathComponent:@"customization"]) ||
        ![data writeToFile:[draft stringByAppendingPathComponent:@"menu.json"] atomically:YES]) return NO;
    if (!NCLRMenuRealDirectory(current)) return [fm moveItemAtPath:draft toPath:current error:NULL];
    return [fm replaceItemAtURL:[NSURL fileURLWithPath:current] withItemAtURL:[NSURL fileURLWithPath:draft]
                 backupItemName:nil options:NSFileManagerItemReplacementUsingNewMetadataOnly
               resultingItemURL:NULL error:NULL];
}
