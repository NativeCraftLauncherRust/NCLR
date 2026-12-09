#import "NCLRJavaMods.h"
#import <zlib.h>
#import <sys/stat.h>

static const NSUInteger NCLRJarMaxBytes = 256 * 1024 * 1024;
static const uint64_t NCLRJarMaxExpanded = 1024ULL * 1024 * 1024;
static const NSUInteger NCLRJarMaxMetadata = 1024 * 1024;

static id JarFailure(NSError **error, NSString *message) {
    if (error) *error = [NSError errorWithDomain:@"NCLRJavaMod" code:1
                                      userInfo:@{NSLocalizedDescriptionKey: message}];
    return nil;
}

static uint16_t Jar16(const uint8_t *p) {
    return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
}

static uint32_t Jar32(const uint8_t *p) {
    return (uint32_t)Jar16(p) | ((uint32_t)Jar16(p + 2) << 16);
}

static BOOL JarSafePath(NSString *name) {
    if (!name.length || [name hasPrefix:@"/"] || [name containsString:@"\\"] ||
        [name containsString:@":"] ||
        [name rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet].location != NSNotFound) return NO;
    NSArray *parts = [name componentsSeparatedByString:@"/"];
    for (NSUInteger i = 0; i < parts.count; i++) {
        NSString *part = parts[i];
        if ([part isEqual:@".."] || [part isEqual:@"."] || (!part.length && i + 1 < parts.count)) return NO;
    }
    return YES;
}

@interface NCLRJarEntry : NSObject
@property (nonatomic, copy) NSString *name;
@property (nonatomic) NSUInteger offset;
@property (nonatomic) uint32_t compressed;
@property (nonatomic) uint32_t expanded;
@property (nonatomic) uint32_t crc;
@property (nonatomic) uint16_t method;
@end
@implementation NCLRJarEntry
@end

// Each body is streamed through a fixed buffer. Only metadata and nested archives are retained.
static NSData *JarRead(NSData *archive, NCLRJarEntry *entry, BOOL retain, NSError **error) {
    const uint8_t *input = (const uint8_t *)archive.bytes + entry.offset;
    NSMutableData *result = retain ? [NSMutableData data] : nil;
    uint32_t crc = (uint32_t)crc32(0, Z_NULL, 0);
    if (entry.method == 0) {
        if (entry.compressed != entry.expanded) return JarFailure(error, @"JAR 条目的长度无效。");
        crc = (uint32_t)crc32(crc, input, entry.expanded);
        if (retain) [result appendBytes:input length:entry.expanded];
    } else {
        z_stream stream = {0};
        stream.next_in = (Bytef *)input;
        stream.avail_in = entry.compressed;
        if (inflateInit2(&stream, -MAX_WBITS) != Z_OK) return JarFailure(error, @"无法读取 JAR 压缩数据。");
        uint8_t buffer[32768];
        int status;
        do {
            stream.next_out = buffer;
            stream.avail_out = sizeof(buffer);
            status = inflate(&stream, Z_NO_FLUSH);
            NSUInteger count = sizeof(buffer) - stream.avail_out;
            if (stream.total_out > entry.expanded) {
                inflateEnd(&stream);
                return JarFailure(error, @"JAR 解压大小与清单不符。");
            }
            crc = (uint32_t)crc32(crc, buffer, (uInt)count);
            if (retain) [result appendBytes:buffer length:count];
        } while (status == Z_OK);
        BOOL valid = status == Z_STREAM_END && stream.total_out == entry.expanded &&
                     stream.total_in == entry.compressed;
        inflateEnd(&stream);
        if (!valid) return JarFailure(error, @"JAR 压缩数据损坏。");
    }
    if (crc != entry.crc) return JarFailure(error, @"JAR 内容校验失败，请重新下载文件。");
    return result ?: NSData.data;
}

static NSDictionary<NSString *, NCLRJarEntry *> *JarDirectory(NSData *data, uint64_t *budget,
                                                            NSUInteger *entries, NSError **error) {
    if (data.length < 22 || data.length > NCLRJarMaxBytes) return JarFailure(error, @"JAR 无效或超过 256 MB。");
    const uint8_t *bytes = data.bytes;
    NSUInteger end = data.length - 22;
    NSUInteger lower = data.length > 65557 ? data.length - 65557 : 0;
    while (Jar32(bytes + end) != 0x06054b50 || end + 22 + Jar16(bytes + end + 20) != data.length) {
        if (end == lower) return JarFailure(error, @"文件缺少有效的 ZIP 目录。");
        end--;
    }
    uint16_t count = Jar16(bytes + end + 10);
    uint32_t size = Jar32(bytes + end + 12), start = Jar32(bytes + end + 16);
    if (Jar16(bytes + end + 4) || Jar16(bytes + end + 6) ||
        Jar16(bytes + end + 8) != count || count == UINT16_MAX || !count ||
        (uint64_t)start + size != end || *entries + count > 50000) {
        return JarFailure(error, @"JAR 目录超出限制，或使用了不支持的分卷／ZIP64 格式。");
    }
    *entries += count;
    NSMutableDictionary *directory = [NSMutableDictionary dictionary];
    NSMutableArray<NSValue *> *ranges = [NSMutableArray array];
    NSUInteger cursor = start;
    for (NSUInteger i = 0; i < count; i++) {
        if (cursor > end || end - cursor < 46 || Jar32(bytes + cursor) != 0x02014b50)
            return JarFailure(error, @"JAR 目录条目损坏。");
        const uint8_t *header = bytes + cursor;
        uint16_t flags = Jar16(header + 8), method = Jar16(header + 10);
        NSUInteger nameLength = Jar16(header + 28);
        NSUInteger length = 46 + nameLength + Jar16(header + 30) + Jar16(header + 32);
        if (length > end - cursor || Jar16(header + 34) || (flags & ~(0x800 | 8 | 6)) ||
            (method != 0 && method != 8)) return JarFailure(error, @"JAR 包含加密或不支持的压缩条目。");
        NSData *nameData = [data subdataWithRange:NSMakeRange(cursor + 46, nameLength)];
        NSString *name = [[NSString alloc] initWithData:nameData encoding:NSUTF8StringEncoding];
        if (!JarSafePath(name) || directory[name]) return JarFailure(error, @"JAR 包含不安全或重复的路径。");
        uint32_t mode = (Jar32(header + 38) >> 16) & S_IFMT;
        if (mode && mode != S_IFREG && mode != S_IFDIR) return JarFailure(error, @"JAR 包含符号链接或特殊文件。");
        NSString *extension = name.pathExtension.lowercaseString;
        if ([@[@"dylib", @"so", @"dll", @"jnilib"] containsObject:extension])
            return JarFailure(error, @"此 JAR 携带原生动态库，当前无法导入。");
        NCLRJarEntry *entry = [NCLRJarEntry new];
        entry.name = name;
        entry.method = method;
        entry.compressed = Jar32(header + 20);
        entry.expanded = Jar32(header + 24);
        entry.crc = Jar32(header + 16);
        NSUInteger local = Jar32(header + 42);
        if (entry.expanded > NCLRJarMaxBytes || entry.expanded > *budget ||
            local > start || start - local < 30 || Jar32(bytes + local) != 0x04034b50)
            return JarFailure(error, @"JAR 内容超出大小限制或本地条目损坏。");
        const uint8_t *localHeader = bytes + local;
        NSUInteger localName = Jar16(localHeader + 26);
        entry.offset = local + 30 + localName + Jar16(localHeader + 28);
        if (Jar16(localHeader + 6) != flags || Jar16(localHeader + 8) != method ||
            localName != nameLength || entry.offset > start || entry.compressed > start - entry.offset ||
            memcmp(bytes + local + 30, nameData.bytes, nameLength) != 0)
            return JarFailure(error, @"JAR 本地条目与目录不一致。");
        *budget -= entry.expanded;
        [ranges addObject:[NSValue valueWithRange:NSMakeRange(local, entry.offset + entry.compressed - local)]];
        directory[name] = entry;
        cursor += length;
    }
    if (cursor != end) return JarFailure(error, @"JAR 目录长度无效。");
    [ranges sortUsingComparator:^NSComparisonResult(NSValue *a, NSValue *b) {
        return a.rangeValue.location < b.rangeValue.location ? NSOrderedAscending : NSOrderedDescending;
    }];
    NSUInteger previousEnd = 0;
    for (NSValue *value in ranges) {
        NSRange range = value.rangeValue;
        if (range.location < previousEnd) return JarFailure(error, @"JAR 包含重叠的条目。");
        previousEnd = NSMaxRange(range);
    }
    return directory;
}

static BOOL JarModID(NSString *identifier) {
    if (![identifier isKindOfClass:NSString.class] || identifier.length < 2 || identifier.length > 64) return NO;
    unichar first = [identifier characterAtIndex:0];
    NSCharacterSet *allowed = [NSCharacterSet characterSetWithCharactersInString:@"abcdefghijklmnopqrstuvwxyz0123456789_-"];
    return first >= 'a' && first <= 'z' &&
        [identifier rangeOfCharacterFromSet:allowed.invertedSet].location == NSNotFound;
}

static NSDictionary *JarInspectData(NSData *data, NSUInteger depth, uint64_t *budget,
                                   NSUInteger *entries, NSError **error) {
    if (depth > 4) return JarFailure(error, @"嵌套 JAR 超过四层限制。");
    NSDictionary<NSString *, NCLRJarEntry *> *directory = JarDirectory(data, budget, entries, error);
    if (!directory) return nil;
    for (NCLRJarEntry *entry in directory.allValues) {
        if (!JarRead(data, entry, NO, error)) return nil;
    }
    NCLRJarEntry *manifest = directory[@"fabric.mod.json"];
    if (!manifest) {
        NSString *loader = directory[@"quilt.mod.json"] ? @"Quilt" :
            directory[@"META-INF/neoforge.mods.toml"] ? @"NeoForge" :
            (directory[@"META-INF/mods.toml"] || directory[@"mcmod.info"]) ? @"Forge 系列" : nil;
        if (loader) return JarFailure(error, [NSString stringWithFormat:@"检测到 %@ 元数据，当前仅接受 Fabric JAR。", loader]);
        return JarFailure(error, @"JAR 中没有 fabric.mod.json，无法识别为 Fabric 模组。");
    }
    if (manifest.expanded > NCLRJarMaxMetadata) return JarFailure(error, @"fabric.mod.json 超过 1 MB 限制。");
    NSData *jsonData = JarRead(data, manifest, YES, error);
    if (!jsonData) return nil;
    id parsed = [NSJSONSerialization JSONObjectWithData:jsonData options:0 error:error];
    if (![parsed isKindOfClass:NSDictionary.class]) return JarFailure(error, @"fabric.mod.json 必须是 JSON 对象。");
    NSDictionary *json = parsed;
    NSNumber *schema = json[@"schemaVersion"];
    if (schema && (![schema isKindOfClass:NSNumber.class] ||
        (schema.doubleValue != 0 && schema.doubleValue != 1)))
        return JarFailure(error, @"不支持此 Fabric 元数据版本。");
    NSString *identifier = json[@"id"], *version = json[@"version"];
    if (!JarModID(identifier) || ![version isKindOfClass:NSString.class] || !version.length)
        return JarFailure(error, @"Fabric 模组 ID 或版本无效。");
    for (NSString *key in @[@"name", @"description", @"environment"]) {
        if (json[key] && ![json[key] isKindOfClass:NSString.class])
            return JarFailure(error, [NSString stringWithFormat:@"Fabric %@ 字段格式无效。", key]);
    }
    if (json[@"environment"] && ![@[@"*", @"client", @"server"] containsObject:json[@"environment"]])
        return JarFailure(error, @"Fabric environment 字段无效。");
    NSMutableArray *authors = [NSMutableArray array];
    id people = json[@"authors"] ?: @[];
    if (![people isKindOfClass:NSArray.class]) return JarFailure(error, @"Fabric 作者字段格式无效。");
    for (id person in people) {
        id name = [person isKindOfClass:NSDictionary.class] ? person[@"name"] : person;
        if (![name isKindOfClass:NSString.class]) return JarFailure(error, @"Fabric 作者名称无效。");
        [authors addObject:name];
    }
    NSMutableDictionary *dependencies = [NSMutableDictionary dictionary];
    for (NSString *key in @[@"depends", @"breaks", @"conflicts", @"recommends", @"suggests"]) {
        id values = json[key] ?: @{};
        if (![values isKindOfClass:NSDictionary.class]) return JarFailure(error, @"Fabric 依赖字段格式无效。");
        for (NSString *dependency in values) {
            id ranges = values[dependency];
            NSArray *list = [ranges isKindOfClass:NSArray.class] ? ranges : @[ranges];
            if (!JarModID(dependency) || !list.count) return JarFailure(error, @"Fabric 依赖 ID 或版本范围无效。");
            for (id range in list) {
                if (![range isKindOfClass:NSString.class] || ![range length])
                    return JarFailure(error, @"Fabric 依赖版本范围无效。");
            }
        }
        dependencies[key] = values;
    }
    id nested = json[@"jars"] ?: @[];
    if (![nested isKindOfClass:NSArray.class]) return JarFailure(error, @"Fabric 嵌套 JAR 字段格式无效。");
    NSMutableArray *nestedInfo = [NSMutableArray array];
    NSMutableSet *nestedNames = [NSMutableSet set];
    for (id item in nested) {
        NSString *name = [item isKindOfClass:NSDictionary.class] ? item[@"file"] : nil;
        if (![name isKindOfClass:NSString.class] || !JarSafePath(name) || [nestedNames containsObject:name])
            return JarFailure(error, @"Fabric 嵌套 JAR 路径无效或重复。");
        [nestedNames addObject:name];
        NCLRJarEntry *entry = directory[name];
        if (!entry || ![name.pathExtension.lowercaseString isEqual:@"jar"] || entry.expanded > 64 * 1024 * 1024)
            return JarFailure(error, @"Fabric 嵌套 JAR 缺失或超过 64 MB。");
        NSData *body = JarRead(data, entry, YES, error);
        if (!body) return nil;
        NSDictionary *info = JarInspectData(body, depth + 1, budget, entries, error);
        if (!info) return nil;
        [nestedInfo addObject:info];
    }
    return @{@"id": identifier, @"version": version, @"loader": @"Fabric",
             @"name": json[@"name"] ?: identifier, @"description": json[@"description"] ?: @"",
             @"authors": authors, @"dependencies": dependencies, @"nested": nestedInfo,
             @"environment": json[@"environment"] ?: @"*", @"status": @"identified"};
}

NSDictionary *NCLRJavaModInspect(NSString *path, NSError **error) {
    NSDictionary *attributes = [NSFileManager.defaultManager attributesOfItemAtPath:path error:error];
    if (!attributes) return nil;
    if (![attributes[NSFileType] isEqual:NSFileTypeRegular] ||
        [attributes[NSFileSize] unsignedLongLongValue] > NCLRJarMaxBytes)
        return JarFailure(error, @"请选择不超过 256 MB 的普通 JAR 文件。");
    NSData *data = [NSData dataWithContentsOfFile:path options:NSDataReadingMappedIfSafe error:error];
    if (!data) return nil;
    uint64_t budget = NCLRJarMaxExpanded;
    NSUInteger entries = 0;
    return JarInspectData(data, 0, &budget, &entries, error);
}

static NSDictionary *JarImport(NSURL *source, NSString *directory, NSError **error) {
    if (!source.isFileURL || ![source.pathExtension.lowercaseString isEqual:@"jar"])
        return JarFailure(error, @"请选择 .jar 文件。");
    NSFileManager *files = NSFileManager.defaultManager;
    if (![files createDirectoryAtPath:directory withIntermediateDirectories:YES attributes:nil error:error]) return nil;
    NSString *staged = [directory stringByAppendingPathComponent:[@".import-" stringByAppendingString:NSUUID.UUID.UUIDString]];
    BOOL scoped = [source startAccessingSecurityScopedResource];
    NSDictionary *attributes = [files attributesOfItemAtPath:source.path error:error];
    if (!attributes || ![attributes[NSFileType] isEqual:NSFileTypeRegular] ||
        [attributes[NSFileSize] unsignedLongLongValue] > NCLRJarMaxBytes) {
        if (scoped) [source stopAccessingSecurityScopedResource];
        return JarFailure(error, @"请选择不超过 256 MB 的普通 JAR 文件。");
    }
    BOOL copied = [files copyItemAtURL:source toURL:[NSURL fileURLWithPath:staged] error:error];
    if (scoped) [source stopAccessingSecurityScopedResource];
    if (!copied) { [files removeItemAtPath:staged error:nil]; return nil; }
    NSDictionary *info = NCLRJavaModInspect(staged, error);
    if (info) {
        NSArray *installed = [files contentsOfDirectoryAtPath:directory error:error];
        if (!installed) info = nil;
        for (NSString *name in installed) {
            if (![name.pathExtension.lowercaseString isEqual:@"jar"]) continue;
            NSDictionary *other = NCLRJavaModInspect([directory stringByAppendingPathComponent:name], nil);
            if (other && [other[@"id"] isEqual:info[@"id"]]) {
                info = JarFailure(error, [NSString stringWithFormat:@"模组 ID %@ 已存在，请先删除旧版本。", other[@"id"]]);
                break;
            }
        }
    }
    if (info) {
        NSString *name = [source.lastPathComponent.stringByDeletingPathExtension stringByAppendingPathExtension:@"jar"];
        if (!JarSafePath(name)) info = JarFailure(error, @"JAR 文件名包含无效字符。");
        else if (![files moveItemAtPath:staged toPath:[directory stringByAppendingPathComponent:name] error:error]) info = nil;
    }
    [files removeItemAtPath:staged error:nil];
    return info;
}

NSDictionary *NCLRJavaModImport(NSURL *source, NSString *directory, NSError **error) {
    @synchronized (NCLRJarEntry.class) {
        return JarImport(source, directory, error);
    }
}

NSString *NCLRJavaModDetails(NSDictionary *metadata) {
    NSMutableArray *lines = [NSMutableArray arrayWithArray:@[
        [NSString stringWithFormat:@"Fabric · %@ · %@", metadata[@"id"], metadata[@"version"]],
        [NSString stringWithFormat:@"作者 %@", [metadata[@"authors"] count] ? [metadata[@"authors"] componentsJoinedByString:@", "] : @"未提供"],
        @"已识别 · 依赖及游戏功能待验证",
        @"当前构建支持导入管理，Fabric 游戏运行桥接仍在开发。",
    ]];
    if ([metadata[@"description"] length]) [lines addObject:metadata[@"description"]];
    NSDictionary *dependencies = metadata[@"dependencies"];
    for (NSString *kind in @[@"depends", @"breaks", @"conflicts", @"recommends", @"suggests"]) {
        NSDictionary *values = dependencies[kind];
        for (NSString *identifier in [values.allKeys sortedArrayUsingSelector:@selector(compare:)]) {
            id range = values[identifier];
            NSString *requirement = [range isKindOfClass:NSArray.class] ? [range componentsJoinedByString:@" 或 "] : range;
            [lines addObject:[NSString stringWithFormat:@"%@ · %@ %@", kind, identifier, requirement]];
        }
    }
    for (NSDictionary *nested in metadata[@"nested"]) {
        [lines addObject:[NSString stringWithFormat:@"内嵌 %@ %@", nested[@"id"], nested[@"version"]]];
    }
    return [lines componentsJoinedByString:@"\n"];
}
