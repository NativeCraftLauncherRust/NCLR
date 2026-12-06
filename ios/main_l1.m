#import <UIKit/UIKit.h>
#import "NCLRSidebar.h"
#import "NCLRTouchpad.h"
#import <AVFoundation/AVFoundation.h>
#import <CoreMotion/CoreMotion.h>
#import <CoreImage/CoreImage.h>
#import <GameController/GameController.h>
#import <SceneKit/SceneKit.h>
#import <objc/runtime.h>
#import <Security/Security.h>
#import <CommonCrypto/CommonDigest.h>
#import <AuthenticationServices/AuthenticationServices.h>
#import <SafariServices/SafariServices.h>
#import <QuartzCore/QuartzCore.h>
#import <stdlib.h>
#import <os/lock.h>
#include <fcntl.h>
#include <unistd.h>
#include <string.h>
#include <math.h>
#include <stdint.h>
#include <limits.h>
#include <execinfo.h>
#include <signal.h>

extern int horizon_ios_run(const char *resources, const char *game_dir);
extern void horizon_ios_add_motion(double dx, double dy);
extern void horizon_ios_set_hardware_input(int attached, int mouse);
extern void horizon_ios_note_keyboard_mouse(void);
extern int horizon_ios_pointer_hidden(void);
extern void horizon_ios_hardware_key(uint16_t usage, int pressed, int repeat, uint8_t modifiers);
extern void horizon_ios_hardware_mouse_motion(double dx, double dy, double x, double y);
extern void horizon_ios_hardware_mouse_button(int button, int pressed);
extern void horizon_ios_hardware_mouse_scroll(double dx, double dy);
extern void horizon_ios_text_commit(const char *text);
extern void horizon_ios_set_text_input_hooks(void (*begin)(void), void (*end)(void));
extern void horizon_ios_gamepad(unsigned int buttons, float lx, float ly,
                                float rx, float ry, float lt, float rt);
extern void horizon_ios_gamepad_connected(int connected);
extern void horizon_ios_gamepad_style(int style);
extern void horizon_ios_set_virtual_mouse(int active);
extern void horizon_ios_touch(uint64_t touch_id, int phase, double x, double y);

// The game owns the pointer (and draws its own cursor) for as long as the
// engine runs; the launcher wants the system pointer back the moment it stops.
// The pointer is hidden rather than left beside the game's cursor: two cursors
// can only disagree about where a click lands.
static BOOL NCLRPointerLockWanted = NO;

/// iPadOS is the platform that grants the pointer lock this game asks for. On
/// iPhone the same request left the system pointer hidden while the game did
/// not draw a cursor of its own, so the menus lost their dot; the phone keeps
/// the system pointer instead.
static BOOL NCLRPointerLockAvailable(void) {
    return UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPad;
}

@interface UIViewController (NCLRPointerLock)
@end
@implementation UIViewController (NCLRPointerLock)
- (BOOL)prefersPointerLocked {
    return NCLRPointerLockAvailable() && NCLRPointerLockWanted &&
           horizon_ios_pointer_hidden() != 0;
}
// While the game runs its own screen, the home indicator and the edge gestures
// sit on top of the hotbar and the touch controls: hide the indicator, defer
// the first edge swipe, and hide the status bar if the app lets a controller
// choose.
- (BOOL)prefersHomeIndicatorAutoHidden {
    return NCLRPointerLockWanted;
}
- (BOOL)prefersStatusBarHidden {
    return NCLRPointerLockWanted;
}
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures {
    return NCLRPointerLockWanted ? UIRectEdgeAll : UIRectEdgeNone;
}
@end

@class NCLRResourcePreparer;
static NSString *const NCLRPrepareProgressNotification = @"NCLRPrepareProgress";
static NSString *const NCLRPrepareFinishedNotification = @"NCLRPrepareFinished";
static NSString *const NCLRAvatarUpdatedNotification = @"NCLRAvatarUpdated";

static UIVisualEffectView *NCLRAddBlur(UIView *view, BOOL dark) {
    UIBlurEffectStyle style = dark ? UIBlurEffectStyleSystemUltraThinMaterialDark
                                   : UIBlurEffectStyleSystemUltraThinMaterialLight;
    UIVisualEffectView *blur = [[UIVisualEffectView alloc] initWithEffect:[UIBlurEffect effectWithStyle:style]];
    blur.translatesAutoresizingMaskIntoConstraints = NO;
    blur.userInteractionEnabled = NO;
    [view insertSubview:blur atIndex:0];
    [NSLayoutConstraint activateConstraints:@[
        [blur.leadingAnchor constraintEqualToAnchor:view.leadingAnchor],
        [blur.trailingAnchor constraintEqualToAnchor:view.trailingAnchor],
        [blur.topAnchor constraintEqualToAnchor:view.topAnchor],
        [blur.bottomAnchor constraintEqualToAnchor:view.bottomAnchor],
    ]];
    return blur;
}

static char NCLRAvatarRequestKey;

static void NCLRLoadRemoteAvatar(NSString *url, UIImageView *imageView, UILabel *fallback) {
    if (!imageView) return;
    NSString *previous = objc_getAssociatedObject(imageView, &NCLRAvatarRequestKey);
    if ([previous isEqualToString:url]) return;
    objc_setAssociatedObject(imageView, &NCLRAvatarRequestKey, url, OBJC_ASSOCIATION_COPY_NONATOMIC);
    imageView.image = nil;
    imageView.hidden = NO;
    fallback.hidden = NO;
    NSURL *address = url.length ? [NSURL URLWithString:url] : nil;
    if (![address.scheme.lowercaseString isEqualToString:@"https"]) return;

    static NSCache<NSString *, UIImage *> *cache;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        cache = [NSCache new];
        cache.countLimit = 32;
    });
    __weak UIImageView *weakImageView = imageView;
    __weak UILabel *weakFallback = fallback;
    void (^display)(UIImage *) = ^(UIImage *image) {
        UIImageView *target = weakImageView;
        if (!target || ![objc_getAssociatedObject(target, &NCLRAvatarRequestKey) isEqualToString:url]) return;
        target.image = image;
        target.hidden = NO;
        weakFallback.hidden = NO;
        if (!image) objc_setAssociatedObject(target, &NCLRAvatarRequestKey, nil, OBJC_ASSOCIATION_COPY_NONATOMIC);
    };
    UIImage *cached = [cache objectForKey:url];
    if (cached) {
        display(cached);
        return;
    }
    NSURLRequest *request = [NSURLRequest requestWithURL:address
        cachePolicy:NSURLRequestUseProtocolCachePolicy timeoutInterval:12];
    [[NSURLSession.sharedSession dataTaskWithRequest:request
        completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
            UIImage *image = !error && [(NSHTTPURLResponse *)response statusCode] == 200 && data.length > 0
                ? [UIImage imageWithData:data] : nil;
            if (image) [cache setObject:image forKey:url];
            dispatch_async(dispatch_get_main_queue(), ^{ display(image); });
        }] resume];
}
@interface NCLRResourcePreparer : NSObject
+ (instancetype)shared;
- (void)prepareWithProgress:(void (^)(NSString *line))progress
                 completion:(void (^)(NSString *error))completion;
@property (nonatomic, copy) NSString *lastLine;
@property (nonatomic, assign) float progressValue;
@property (nonatomic, assign) BOOL preparing;
@property (atomic, assign) BOOL cancelRequested;
@property (nonatomic, assign) BOOL cancellable;
@property (atomic, strong) NSURLSession *downloadSession;
- (void)cancel;
@end

/// Called from the Rust assembler once per generated table, so the launcher
/// shows real progress while the phone builds the resource tree.
void NCLRAssemblyProgress(int done, int total) {
    if (total <= 0) return;
    dispatch_async(dispatch_get_main_queue(), ^{
        NCLRResourcePreparer *preparer = NCLRResourcePreparer.shared;
        NSString *line = [NSString stringWithFormat:@"生成资源表 %d/%d…", done, total];
        preparer.lastLine = line;
        preparer.progressValue = 0.90f + 0.06f * ((float)done / (float)total);
        [[NSNotificationCenter defaultCenter] postNotificationName:NCLRPrepareProgressNotification
                                                            object:preparer
                                                          userInfo:@{@"line": line}];
    });
}
extern const char *horizon_ios_assemble_from_jar(const char *client_jar, const char *index,
                                                 const char *store, const char *out);


static NSString *const kNCLRService = @"dev.zrxmaxlnx.nclr.launcher";
static NSString *const kNCLRAccount = @"minecraft-access-token";
static NSString *const kNCLRClientKey = @"NCLRMicrosoftClientID";
static NSString *const kNCLRDefaultClientID = @"da723f82-1e03-48ef-b3ae-313b2e4c34ca";
static NSString *const kNCLRAccountNameKey = @"NCLRAccountName";
static NSString *const kNCLRAccountUUIDKey = @"NCLRAccountUUID";

static NSString *NCLRAvatarURLForName(NSString *name) {
    NSCharacterSet *invalid = [[NSCharacterSet characterSetWithCharactersInString:
        @"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_"] invertedSet];
    if (name.length == 0 || name.length > 16 || [name rangeOfCharacterFromSet:invalid].location != NSNotFound) return nil;
    return [NSString stringWithFormat:@"https://minotar.net/helm/%@/128", name];
}

static NSString *NCLRString(id value);
static NSString *NCLRDocuments(void);

/// Offline accounts live beside the game as one JSON file each in
/// `Documents/account`. The launcher reads them on start so a profile can be
/// dropped in without signing in. Java's `UUID.nameUUIDFromBytes` (MD5,
/// version 3) over `OfflinePlayer:<name>` is the id the game expects.
static NSString *NCLROfflineDirectory(void) {
    return [NCLRDocuments() stringByAppendingPathComponent:@"account"];
}

static NSString *NCLROfflineUUID(NSString *name) {
    NSString *seed = [@"OfflinePlayer:" stringByAppendingString:name];
    unsigned char digest[CC_MD5_DIGEST_LENGTH];
    CC_MD5(seed.UTF8String, (CC_LONG)strlen(seed.UTF8String), digest);
    digest[6] = (unsigned char)((digest[6] & 0x0F) | 0x30);
    digest[8] = (unsigned char)((digest[8] & 0x3F) | 0x80);
    NSMutableString *hex = [NSMutableString stringWithCapacity:32];
    for (int index = 0; index < CC_MD5_DIGEST_LENGTH; index++) {
        [hex appendFormat:@"%02x", digest[index]];
    }
    return hex;
}

static NSString *NCLROfflinePath(NSString *directory, id value) {
    NSString *name = NCLRString(value);
    if (name.length == 0) return nil;
    BOOL absolute = [name hasPrefix:@"/"] || [name containsString:@":"];
    NSString *path = absolute ? name : [directory stringByAppendingPathComponent:name];
    return [NSFileManager.defaultManager fileExistsAtPath:path] ? path : nil;
}

static NSArray<NSDictionary *> *NCLROfflineProfiles(void) {
    NSString *directory = NCLROfflineDirectory();
    NSMutableArray<NSDictionary *> *profiles = [NSMutableArray array];
    NSCharacterSet *hexSet = [[NSCharacterSet characterSetWithCharactersInString:@"0123456789abcdef"] invertedSet];
    for (NSString *name in [[NSFileManager.defaultManager contentsOfDirectoryAtPath:directory error:nil]
                                sortedArrayUsingSelector:@selector(compare:)]) {
        if (![name.pathExtension.lowercaseString isEqualToString:@"json"]) continue;
        NSString *path = [directory stringByAppendingPathComponent:name];
        NSData *data = [NSData dataWithContentsOfFile:path];
        id json = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        if (![json isKindOfClass:NSDictionary.class]) continue;
        NSString *player = [NCLRString(json[@"name"])
            stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
        if (NCLRAvatarURLForName(player) == nil) continue;
        NSString *uuid = [[NCLRString(json[@"uuid"]) stringByReplacingOccurrencesOfString:@"-" withString:@""] lowercaseString];
        if (uuid.length != 32 || [uuid rangeOfCharacterFromSet:hexSet].location != NSNotFound) {
            uuid = NCLROfflineUUID(player);
        }
        [profiles addObject:@{
            @"name": player,
            @"uuid": uuid,
            @"file": name,
            @"active": @([json[@"active"] boolValue]),
            @"skin": NCLROfflinePath(directory, json[@"skin"]) ?: @"",
            @"cape": NCLROfflinePath(directory, json[@"cape"]) ?: @"",
            @"slim": @([json[@"slim"] boolValue]),
        }];
    }
    return profiles;
}

/// The profile marked `"active": true`, else the first file by name.
static NSDictionary *NCLRActiveOfflineProfile(void) {
    NSArray<NSDictionary *> *profiles = NCLROfflineProfiles();
    for (NSDictionary *profile in profiles) {
        if ([profile[@"active"] boolValue]) return profile;
    }
    return profiles.firstObject;
}

@class NCLRRootController;
typedef NS_ENUM(NSInteger, NCLRThemeMode) {
    NCLRThemeModeSystem = 0,
    NCLRThemeModeDark = 1,
    NCLRThemeModeLight = 2,
};

static BOOL NCLRDarkMode = YES;
static NCLRThemeMode NCLRThemeModeValue = NCLRThemeModeSystem;
static NSString *const kNCLRThemeKey = @"NCLRThemeDark";
static NSString *const kNCLRThemeModeKey = @"NCLRThemeMode";
static NSString *const kNCLRResourceConcurrencyKey = @"NCLRResourceDownloadConcurrency";
static NSString *const kNCLRPageTransitionBlurKey = @"NCLRPageTransitionBlurEnabled";
static NSString *const NCLRPageTransitionBlurPreferenceChangedNotification =
    @"NCLRPageTransitionBlurPreferenceChanged";

static BOOL NCLRPageTransitionBlurEnabled(void) {
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    NSNumber *saved = [defaults objectForKey:kNCLRPageTransitionBlurKey];
    return saved == nil ? NO : saved.boolValue;
}

static NSInteger NCLRResourceDownloadConcurrency(void) {
    NSInteger value = [[NSUserDefaults standardUserDefaults] integerForKey:kNCLRResourceConcurrencyKey];
    return (value >= 1 && value <= 64) ? value : 4;
}

static void NCLRThemeResolveFromTraitCollection(UITraitCollection *traitCollection) {
    if (NCLRThemeModeValue == NCLRThemeModeDark) {
        NCLRDarkMode = YES;
    } else if (NCLRThemeModeValue == NCLRThemeModeLight) {
        NCLRDarkMode = NO;
    } else {
        UIUserInterfaceStyle style = traitCollection.userInterfaceStyle;
        if (style == UIUserInterfaceStyleUnspecified) {
            style = UITraitCollection.currentTraitCollection.userInterfaceStyle;
        }
        NCLRDarkMode = style != UIUserInterfaceStyleLight;
    }
}

static void NCLRThemeLoad(void) {
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    NSNumber *savedMode = [defaults objectForKey:kNCLRThemeModeKey];
    if ([savedMode isKindOfClass:NSNumber.class]) {
        NSInteger mode = MAX(NCLRThemeModeSystem, MIN(NCLRThemeModeLight, savedMode.integerValue));
        NCLRThemeModeValue = (NCLRThemeMode)mode;
    } else {
        NSNumber *legacyDark = [defaults objectForKey:kNCLRThemeKey];
        NCLRThemeModeValue = [legacyDark isKindOfClass:NSNumber.class]
            ? (legacyDark.boolValue ? NCLRThemeModeDark : NCLRThemeModeLight)
            : NCLRThemeModeSystem;
    }
    NCLRThemeResolveFromTraitCollection(UITraitCollection.currentTraitCollection);
}

static void NCLRThemeSet(NCLRThemeMode mode, UITraitCollection *traitCollection) {
    NCLRThemeModeValue = mode;
    [[NSUserDefaults standardUserDefaults] setInteger:mode forKey:kNCLRThemeModeKey];
    [[NSUserDefaults standardUserDefaults] removeObjectForKey:kNCLRThemeKey];
    NCLRThemeResolveFromTraitCollection(traitCollection);
}

static UIUserInterfaceStyle NCLRThemeOverrideStyle(void) {
    if (NCLRThemeModeValue == NCLRThemeModeDark) return UIUserInterfaceStyleDark;
    if (NCLRThemeModeValue == NCLRThemeModeLight) return UIUserInterfaceStyleLight;
    return UIUserInterfaceStyleUnspecified;
}

/// The launcher palette is authored for the dark theme. Light mode inverts
/// near-neutral colours so backgrounds, cards, text and hairlines flip
/// together; saturated accents keep their hue.
static UIColor *NCLRColor(CGFloat r, CGFloat g, CGFloat b, CGFloat a) {
    if (!NCLRDarkMode) {
        if (g >= 0.65 && g - r >= 0.22 && g - b >= 0.15) {
            return [UIColor colorWithRed:0.08 green:0.39 blue:0.23 alpha:a];
        }
        CGFloat hi = MAX(r, MAX(g, b));
        CGFloat lo = MIN(r, MIN(g, b));
        if (hi - lo <= 0.10 || hi <= 0.12) {
            if (hi >= 0.86) {
                CGFloat ink = 0.08 + 0.18 * (1.0 - hi);
                r = ink; g = ink; b = ink;
            } else if (hi >= 0.30) {
                CGFloat ink = 0.26 + 0.55 * (1.0 - hi);
                r = ink; g = ink; b = ink;
            } else {
                r = 1.0 - r; g = 1.0 - g; b = 1.0 - b;
            }
        }
    }
    return [UIColor colorWithRed:r green:g blue:b alpha:a];
}

static UIColor *NCLRSurface(void) {
    return NCLRDarkMode ? [UIColor colorWithRed:0.075 green:0.095 blue:0.115 alpha:1]
                        : [UIColor colorWithRed:1.0 green:1.0 blue:1.0 alpha:1];
}

static UIColor *NCLRCanvas(void) {
    return NCLRDarkMode ? [UIColor colorWithRed:0.045 green:0.065 blue:0.085 alpha:1]
                        : [UIColor colorWithRed:0.906 green:0.910 blue:0.929 alpha:1];
}

static UIColor *NCLRSunkenSurface(void) {
    return NCLRDarkMode ? [UIColor colorWithRed:0.015 green:0.035 blue:0.055 alpha:1]
                        : [UIColor colorWithRed:0.875 green:0.886 blue:0.906 alpha:1];
}

static UIColor *NCLRRaisedSurface(void) {
    return NCLRDarkMode ? [UIColor colorWithRed:0.105 green:0.135 blue:0.165 alpha:1]
                        : [UIColor colorWithRed:0.933 green:0.937 blue:0.953 alpha:1];
}

static UIColor *NCLRBorder(void) {
    return NCLRDarkMode ? [UIColor colorWithRed:0.075 green:0.095 blue:0.115 alpha:1]
                        : [UIColor colorWithRed:0.92 green:0.95 blue:0.95 alpha:1];
}

static UIColor *NCLRAccent(void) {
    return NCLRDarkMode ? [UIColor colorWithRed:0.30 green:0.85 blue:0.68 alpha:1]
                        : [UIColor colorWithRed:0.05 green:0.39 blue:0.31 alpha:1];
}

static UIColor *NCLRSidebarSelectionColor(void) {
    return NCLRDarkMode ? [UIColor colorWithWhite:1.0 alpha:0.10]
                        : [UIColor colorWithWhite:0.55 alpha:0.22];
}

static UIColor *NCLRSidebarSelectedForeground(void) {
    return NCLRDarkMode ? [UIColor colorWithWhite:0.94 alpha:1.0]
                        : [UIColor colorWithWhite:0.14 alpha:1.0];
}

static UIColor *NCLRSidebarUnselectedForeground(void) {
    return NCLRDarkMode ? [UIColor colorWithWhite:0.68 alpha:1.0]
                        : [UIColor colorWithWhite:0.46 alpha:1.0];
}

static BOOL NCLRTokenExpired(NSString *token) {
    NSArray<NSString *> *parts = [token componentsSeparatedByString:@"."];
    if (parts.count != 3) return NO;
    NSString *payload = [[parts[1] stringByReplacingOccurrencesOfString:@"-" withString:@"+"]
                                      stringByReplacingOccurrencesOfString:@"_" withString:@"/"];
    NSUInteger padded = ((payload.length + 3) / 4) * 4;
    payload = [payload stringByPaddingToLength:padded withString:@"=" startingAtIndex:0];
    NSData *data = [[NSData alloc] initWithBase64EncodedString:payload options:0];
    id claims = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    id expiry = [claims isKindOfClass:NSDictionary.class] ? claims[@"exp"] : nil;
    return [expiry isKindOfClass:NSNumber.class] &&
        [expiry doubleValue] <= NSDate.date.timeIntervalSince1970 + 60;
}

static NSString *NCLRString(id value) {
    return [value isKindOfClass:[NSString class]] ? value : nil;
}

static NSString *NCLRDocuments(void) {
    NSArray<NSString *> *paths =
        NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES);
    return paths.firstObject ?: NSTemporaryDirectory();
}

#pragma mark - Startup diagnostics

/// A plain-text breadcrumb trail in Documents (reachable through the Files app
/// because UIFileSharingEnabled is on). A device that crashes or shows a black
/// screen before a debugger can attach leaves its last stage and signal here,
/// which is what the iOS 17/18 reports need in order to be fixed by evidence.
static NSString *NCLRStartupLogPath(void) {
    return [NCLRDocuments() stringByAppendingPathComponent:@"nclr-startup.log"];
}

static void NCLRLog(NSString *format, ...) {
    va_list arguments;
    va_start(arguments, format);
    NSString *message = [[NSString alloc] initWithFormat:format arguments:arguments];
    va_end(arguments);
    NSString *line = [NSString stringWithFormat:@"%.3f %@\n",
                      NSDate.date.timeIntervalSince1970, message];
    NSData *data = [line dataUsingEncoding:NSUTF8StringEncoding];
    NSString *path = NCLRStartupLogPath();
    if (![[NSFileManager defaultManager] fileExistsAtPath:path]) {
        [data writeToFile:path atomically:YES];
        return;
    }
    NSFileHandle *handle = [NSFileHandle fileHandleForWritingAtPath:path];
    if (!handle) return;
    @try {
        [handle seekToEndOfFile];
        [handle writeData:data];
    } @catch (__unused NSException *exception) {
    } @finally {
        [handle closeFile];
    }
}

/// The game and whatever the system already plays — Apple Music, a
/// picture-in-picture video — share one output. A plain playback session
/// interrupts them as soon as the engine starts, and a picture-in-picture
/// player pauses with the interruption, so the session is activated mixable.
/// `NCLRGameAudioActive` lets interruption recovery re-arm that session only
/// while the game runs instead of waking a silent session up in the launcher.
static BOOL NCLRGameAudioActive = NO;
static BOOL NCLRVoiceAudioActive = NO;

static void NCLRConfigureAudioSessionForMixing(void) {
    AVAudioSession *audio = AVAudioSession.sharedInstance;
    NSError *error = nil;
    if (![audio setCategory:AVAudioSessionCategoryPlayback
                withOptions:AVAudioSessionCategoryOptionMixWithOthers
                      error:&error]) {
        NCLRLog(@"audio: mixable playback refused: %@", error.localizedDescription);
        error = nil;
        [audio setCategory:AVAudioSessionCategoryPlayback error:&error];
        if (error) NCLRLog(@"audio: playback refused: %@", error.localizedDescription);
    }
    [audio setMode:AVAudioSessionModeDefault error:NULL];
    error = nil;
    if (![audio setActive:YES error:&error]) {
        NCLRLog(@"audio: activation refused: %@", error.localizedDescription);
    }
}

// Voice needs the microphone. PlayAndRecord keeps it available; DefaultToSpeaker plus the
// explicit override below puts the voice out of the loudspeaker. Only while the game runs.
static void NCLRConfigureAudioSessionForVoice(void) {
    AVAudioSession *audio = AVAudioSession.sharedInstance;
    NSError *error = nil;
    // PlayAndRecord alone keeps the microphone available; DefaultToSpeaker plus an
    // explicit speaker override is what actually puts the voice out of the loudspeaker.
    // Use the built-in microphone and speaker; do not negotiate a narrowband headset route.
    if (![audio setCategory:AVAudioSessionCategoryPlayAndRecord
                withOptions:AVAudioSessionCategoryOptionDefaultToSpeaker
                      error:&error]) {
        NCLRLog(@"audio: voice session refused: %@", error.localizedDescription);
        return;
    }
    [audio setMode:AVAudioSessionModeDefault error:NULL];
    for (AVAudioSessionPortDescription *port in audio.availableInputs) {
        if ([port.portType isEqualToString:AVAudioSessionPortBuiltInMic]) {
            [audio setPreferredInput:port error:NULL];
            break;
        }
    }
    [audio setPreferredSampleRate:48000.0 error:NULL];
    [audio setPreferredIOBufferDuration:0.02 error:NULL];
    error = nil;
    if (![audio setActive:YES error:&error]) {
        NCLRLog(@"audio: voice activation refused: %@", error.localizedDescription);
    }
    error = nil;
    if (![audio overrideOutputAudioPort:AVAudioSessionPortOverrideSpeaker error:&error]) {
        NCLRLog(@"audio: speaker override refused: %@", error.localizedDescription);
    }
}

// Voice off: the same configuration. Nothing flips, so the game's own sound never
// changes route, and there is no DSP to leave running.
static void NCLRConfigureAudioSessionForVoiceIdle(void) {
    NCLRConfigureAudioSessionForVoice();
}

#pragma mark - Voice session

// The engine calls this when the voice link starts and stops. No on-screen control: the
// microphone is always live while the game runs and voice is simply on.
void nclr_voice_audio_session(int active) {
    BOOL enabled = active != 0;
    if (enabled == NCLRVoiceAudioActive) return;
    NCLRVoiceAudioActive = enabled;
    if (active) {
        NCLRConfigureAudioSessionForVoice();
    } else if (NCLRGameAudioActive) {
        NCLRConfigureAudioSessionForMixing();
    }
}

// ---- voice microphone service ---------------------------------------------------
// The app owns the microphone and the audio session. A native mod only reads mono f32
// frames through these C functions, so it needs neither AVFoundation nor cpal, and the
// permission prompt stays in the app that declares NSMicrophoneUsageDescription.
static AVAudioEngine *NCLRVoiceMicEngine = nil;
static NSObject *NCLRVoiceMicLock = nil;
static float *NCLRVoiceMicRing = NULL;
static size_t NCLRVoiceMicCapacity = 0;
static size_t NCLRVoiceMicHead = 0;
static size_t NCLRVoiceMicCount = 0;
static int NCLRVoiceMicRate = 0;
// The engine encodes 48 kHz mono; a 44.1 kHz microphone would play back at the wrong
// speed and pitch, which is heard as a muffled, unclear voice.
static AVAudioConverter *NCLRVoiceMicConverter = nil;

static void NCLRVoiceMicWrite(const float *frames, size_t count) {
    if (count == 0) return;
    @synchronized (NCLRVoiceMicLock) {
        if (NCLRVoiceMicRing == NULL) return;
        for (size_t i = 0; i < count; i++) {
            if (NCLRVoiceMicCount < NCLRVoiceMicCapacity) {
                size_t at = (NCLRVoiceMicHead + NCLRVoiceMicCount) % NCLRVoiceMicCapacity;
                NCLRVoiceMicRing[at] = frames[i];
                NCLRVoiceMicCount++;
            } else {
                NCLRVoiceMicRing[NCLRVoiceMicHead] = frames[i];
                NCLRVoiceMicHead = (NCLRVoiceMicHead + 1) % NCLRVoiceMicCapacity;
            }
        }
    }
}

// Starts capture at `sample_rate` frames per second (0: 48 kHz). Returns 1 when the
// microphone runs, 0 when it cannot (no permission, no input route).
int nclr_voice_mic_start(int sample_rate) {
    if (NCLRVoiceMicEngine != nil) return 1;
    NCLRVoiceMicRate = sample_rate > 0 ? sample_rate : 48000;
    // Keep at most 200 ms: after a game stall, resume with recent speech.
    NCLRVoiceMicCapacity = (size_t)NCLRVoiceMicRate / 5;
    NCLRVoiceMicRing = calloc(NCLRVoiceMicCapacity, sizeof(float));
    if (NCLRVoiceMicRing == NULL) return 0;
    NCLRVoiceMicHead = 0;
    NCLRVoiceMicCount = 0;
    if (NCLRVoiceMicLock == nil) NCLRVoiceMicLock = [NSObject new];
    NCLRConfigureAudioSessionForVoice();
    AVAudioEngine *engine = [AVAudioEngine new];
    AVAudioInputNode *input = engine.inputNode;
    AVAudioFormat *format = [input outputFormatForBus:0];
    if (format == nil || format.sampleRate < 8000) {
        free(NCLRVoiceMicRing);
        NCLRVoiceMicRing = NULL;
        return 0;
    }
    AVAudioFormat *target = [[AVAudioFormat alloc] initStandardFormatWithSampleRate:48000.0
                                                                           channels:1];
    // One buffer, reused by every callback: allocating a PCM buffer a hundred times a
    // second on the audio thread is exactly the kind of work that shows up as stutter.
    AVAudioPCMBuffer *converted = [[AVAudioPCMBuffer alloc] initWithPCMFormat:target
                                                               frameCapacity:8192];
    NCLRVoiceMicConverter = nil;
    if (fabs(format.sampleRate - 48000.0) > 0.5 || format.channelCount != 1) {
        NCLRVoiceMicConverter = [[AVAudioConverter alloc] initFromFormat:format toFormat:target];
        NCLRLog(@"voice: microphone %.0f Hz %u ch -> 48 kHz mono (%@)",
                format.sampleRate, (unsigned)format.channelCount,
                NCLRVoiceMicConverter ? @"resampling" : @"converter refused");
        if (NCLRVoiceMicConverter == nil) {
            NCLRLog(@"voice: refusing capture with mismatched sample rate");
            free(NCLRVoiceMicRing);
            NCLRVoiceMicRing = NULL;
            return 0;
        }
    }
    // Always report 48 kHz: `target` is what the ring holds.
    NCLRVoiceMicRate = 48000;
    [input installTapOnBus:0 bufferSize:480 format:format
                     block:^(AVAudioPCMBuffer *buffer, AVAudioTime *when) {
        if (buffer.floatChannelData == NULL || buffer.frameLength == 0) return;
        if (NCLRVoiceMicConverter == nil) {
            NCLRVoiceMicWrite(buffer.floatChannelData[0], (size_t)buffer.frameLength);
            return;
        }
        if (converted == nil) return;
        converted.frameLength = 0;
        __block BOOL supplied = NO;
        NSError *convertError = nil;
        AVAudioConverterInputBlock source =
            ^AVAudioBuffer *(AVAudioPacketCount wanted, AVAudioConverterInputStatus *status) {
            if (supplied) {
                *status = AVAudioConverterInputStatus_NoDataNow;
                return nil;
            }
            supplied = YES;
            *status = AVAudioConverterInputStatus_HaveData;
            return buffer;
        };
        [NCLRVoiceMicConverter convertToBuffer:converted
                                         error:&convertError
                                withInputFromBlock:source];
        if (converted.floatChannelData != NULL && converted.frameLength > 0) {
            NCLRVoiceMicWrite(converted.floatChannelData[0], (size_t)converted.frameLength);
        }
    }];
    NSError *error = nil;
    if (![engine startAndReturnError:&error]) {
        NCLRLog(@"voice: microphone refused: %@", error.localizedDescription);
        [input removeTapOnBus:0];
        free(NCLRVoiceMicRing);
        NCLRVoiceMicRing = NULL;
        return 0;
    }
    NCLRVoiceMicEngine = engine;
    return 1;
}

// Reads up to `max_frames` mono f32 frames and writes their rate to `rate`, if given.
int nclr_voice_mic_read(float *out, int max_frames, int *rate) {
    if (out == NULL || max_frames <= 0) return 0;
    int taken = 0;
    @synchronized (NCLRVoiceMicLock) {
        if (NCLRVoiceMicRing == NULL) return 0;
        size_t want = (size_t)max_frames < NCLRVoiceMicCount ? (size_t)max_frames : NCLRVoiceMicCount;
        for (size_t i = 0; i < want; i++) {
            out[i] = NCLRVoiceMicRing[(NCLRVoiceMicHead + i) % NCLRVoiceMicCapacity];
        }
        NCLRVoiceMicHead = (NCLRVoiceMicHead + want) % NCLRVoiceMicCapacity;
        NCLRVoiceMicCount -= want;
        taken = (int)want;
    }
    if (rate != NULL) *rate = NCLRVoiceMicRate;
    return taken;
}

void nclr_voice_mic_stop(void) {
    if (NCLRVoiceMicEngine != nil) {
        [NCLRVoiceMicEngine.inputNode removeTapOnBus:0];
        [NCLRVoiceMicEngine stop];
        NCLRVoiceMicEngine = nil;
    }
    @synchronized (NCLRVoiceMicLock) {
        float *ring = NCLRVoiceMicRing;
        NCLRVoiceMicRing = NULL;
        NCLRVoiceMicCapacity = 0;
        NCLRVoiceMicHead = 0;
        NCLRVoiceMicCount = 0;
        free(ring);
    }
    // Category stays PlayAndRecord so the game's sound does not jump to the earpiece,
    // but the voice-chat mode (and its echo canceller) is dropped: leaving it on burns a
    // core for as long as the player keeps voice muted.
    NCLRConfigureAudioSessionForVoiceIdle();
}

static char NCLRCrashLogPath[PATH_MAX];

/// Async-signal-safe enough for a last word: the path was copied at install
/// time, and only open/write/backtrace are used before re-raising.
static void NCLRWriteCrashAndReraise(int signalNumber) {
    int descriptor = open(NCLRCrashLogPath, O_WRONLY | O_APPEND | O_CREAT, 0644);
    if (descriptor >= 0) {
        char header[128];
        int length = snprintf(header, sizeof(header), "\nFATAL signal %d\n", signalNumber);
        if (length > 0) {
            ssize_t ignored = write(descriptor, header, (size_t)length);
            (void)ignored;
        }
        void *frames[64];
        int count = backtrace(frames, 64);
        backtrace_symbols_fd(frames, count, descriptor);
        close(descriptor);
    }
    signal(signalNumber, SIG_DFL);
    raise(signalNumber);
}

static void NCLRUncaughtException(NSException *exception) {
    NCLRLog(@"uncaught %@: %@\n%@", exception.name, exception.reason,
            [exception.callStackSymbols componentsJoinedByString:@"\n"]);
}

static void NCLRInstallCrashHandlers(void) {
    NSString *path = NCLRStartupLogPath();
    strlcpy(NCLRCrashLogPath, path.fileSystemRepresentation, sizeof(NCLRCrashLogPath));
    NSSetUncaughtExceptionHandler(&NCLRUncaughtException);
    const int signals[] = {SIGABRT, SIGSEGV, SIGBUS, SIGILL, SIGFPE};
    for (size_t index = 0; index < sizeof(signals) / sizeof(signals[0]); index++) {
        signal(signals[index], NCLRWriteCrashAndReraise);
    }
}

/// Whether this display really shows extended range. The engine asks Metal for an
/// HDR10 (PQ) swapchain, and some iPads answer yes even when the panel cannot show
/// it: the picture then comes out black while the music keeps playing. Gate HDR on
/// the screen's potential EDR headroom instead; an SDR screen gets SDR output.
static BOOL NCLRDisplayOffersHDR(void) {
    if (@available(iOS 16.0, *)) {
        return UIScreen.mainScreen.potentialEDRHeadroom > 1.01;
    }
    return NO;
}

static NSString *NCLRWasmRefusalText(void) {
    NSString *path = [NCLRDocuments() stringByAppendingPathComponent:@"nclr-wasm-refusals.txt"];
    NSString *text = [NSString stringWithContentsOfFile:path
                                              encoding:NSUTF8StringEncoding
                                                 error:nil];
    return [text stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
}

static void NCLRCreateDirectory(NSString *path) {
    [[NSFileManager defaultManager] createDirectoryAtPath:path
                              withIntermediateDirectories:YES
                                               attributes:nil
                                                    error:nil];
}

static NSString *NCLRKeychainRead(void) {
    NSDictionary *query = @{
        (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService : kNCLRService,
        (__bridge id)kSecAttrAccount : kNCLRAccount,
        (__bridge id)kSecReturnData : @YES,
        (__bridge id)kSecMatchLimit : (__bridge id)kSecMatchLimitOne,
    };
    CFTypeRef result = NULL;
    if (SecItemCopyMatching((__bridge CFDictionaryRef)query, &result) != errSecSuccess ||
        result == NULL) {
        return nil;
    }
    NSData *data = (__bridge_transfer NSData *)result;
    return [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
}

static void NCLRKeychainWrite(NSString *value) {
    NSDictionary *query = @{
        (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService : kNCLRService,
        (__bridge id)kSecAttrAccount : kNCLRAccount,
    };
    if (value.length == 0) {
        SecItemDelete((__bridge CFDictionaryRef)query);
        return;
    }
    NSData *data = [value dataUsingEncoding:NSUTF8StringEncoding];
    NSDictionary *update = @{(__bridge id)kSecValueData : data};
    OSStatus status = SecItemUpdate((__bridge CFDictionaryRef)query,
                                    (__bridge CFDictionaryRef)update);
    if (status == errSecItemNotFound) {
        NSMutableDictionary *add = [query mutableCopy];
        add[(__bridge id)kSecValueData] = data;
        add[(__bridge id)kSecAttrAccessible] =
            (__bridge id)kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
        SecItemAdd((__bridge CFDictionaryRef)add, NULL);
    }
}

#pragma mark - Models

@interface NCLRVersion : NSObject
@property (nonatomic, copy) NSString *identifier;
@property (nonatomic, copy) NSString *name;
@property (nonatomic, copy) NSString *gameVersion;
@property (nonatomic, copy) NSString *loader;
@property (nonatomic, assign) BOOL installed;
- (NSDictionary *)dictionary;
+ (instancetype)fromDictionary:(NSDictionary *)dictionary;
@end

@implementation NCLRVersion
- (NSDictionary *)dictionary {
    return @{
        @"identifier" : self.identifier ?: @"",
        @"name" : self.name ?: @"",
        @"gameVersion" : self.gameVersion ?: @"",
        @"loader" : self.loader ?: @"Vanilla",
        @"installed" : @(self.installed),
    };
}
+ (instancetype)fromDictionary:(NSDictionary *)dictionary {
    NCLRVersion *version = [[NCLRVersion alloc] init];
    version.identifier = NCLRString(dictionary[@"identifier"]) ?: @"";
    version.name = NCLRString(dictionary[@"name"]) ?: version.identifier;
    version.gameVersion = NCLRString(dictionary[@"gameVersion"]) ?: version.identifier;
    version.loader = NCLRString(dictionary[@"loader"]) ?: @"Vanilla";
    version.installed = [dictionary[@"installed"] boolValue];
    return version;
}
@end


static NSString *NCLRModIdentifier(NSString *path) {
    // `.hmod` manifests are deflated; the launcher cannot inflate them without
    // linking zlib into the app target. Horizon's packer names every archive
    // `<id>.hmod`, so the file stem is the manifest id.
    (void)path;
    return nil;
}


@interface NCLRDisplayCadence : NSObject
- (void)displayTick:(CADisplayLink *)link;
@end

@implementation NCLRDisplayCadence
- (void)displayTick:(CADisplayLink *)link {
    // Keep the iOS display cadence request active. Metal presents via VSync.
    (void)link;
}
@end

// Runs on a dedicated queue so the 120 FPS render loop cannot starve the
// samples. Device motion is fused and low-pass filtered, then integrated with
// hardware timestamps so frame drops do not change the turn. The manager can
// report unavailable for a moment right after launch, and iOS stops updates
// in the background, so this controller keeps retrying while a game is
// running instead of giving up for the whole session.
@interface NCLRGyro : NSObject
@property (nonatomic, strong) CMMotionManager *motion;
@property (nonatomic, strong) NSOperationQueue *queue;
@property (nonatomic, strong) NSTimer *retry;
@property (nonatomic, weak) UIWindowScene *scene;
@property (nonatomic, assign) CGFloat sensitivity;
@property (nonatomic, assign) BOOL invertX;
@property (nonatomic, assign) BOOL invertY;
@property (nonatomic, assign) BOOL enabled;
@property (nonatomic, assign) double direction;
+ (instancetype)shared;
- (void)startWithScene:(UIWindowScene *)scene
           sensitivity:(CGFloat)sensitivity
               invertX:(BOOL)invertX
               invertY:(BOOL)invertY;
- (void)stop;
@end

@implementation NCLRGyro
+ (instancetype)shared {
    static NCLRGyro *gyro;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ gyro = [[NCLRGyro alloc] init]; });
    return gyro;
}

- (instancetype)init {
    self = [super init];
    if (self) {
        self.queue = [NSOperationQueue new];
        self.queue.maxConcurrentOperationCount = 1;
        self.queue.qualityOfService = NSQualityOfServiceUserInteractive;
        NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
        [center addObserver:self selector:@selector(appBecameActive)
                       name:UIApplicationDidBecomeActiveNotification object:nil];
        [center addObserver:self selector:@selector(appResignedActive)
                       name:UIApplicationWillResignActiveNotification object:nil];
        [center addObserver:self selector:@selector(orientationChanged)
                       name:UIDeviceOrientationDidChangeNotification object:nil];
    }
    return self;
}

- (void)startWithScene:(UIWindowScene *)scene
           sensitivity:(CGFloat)sensitivity
               invertX:(BOOL)invertX
               invertY:(BOOL)invertY {
    self.scene = scene;
    self.sensitivity = sensitivity;
    self.invertX = invertX;
    self.invertY = invertY;
    self.enabled = YES;
    [self readDirection];
    [self attach];
}

- (void)stop {
    self.enabled = NO;
    [self stopUpdates];
}

- (void)appBecameActive {
    if (self.enabled) {
        [self readDirection];
        [self attach];
    }
}

- (void)appResignedActive {
    [self stopUpdates];
}

- (void)orientationChanged {
    if (self.enabled) [self readDirection];
}

// Interface orientation must be read on the main queue. The app is locked to
// landscape, so this sign only flips when the device is rotated 180 degrees.
- (void)readDirection {
    UIInterfaceOrientation orientation = self.scene.interfaceOrientation;
    self.direction = orientation == UIInterfaceOrientationLandscapeLeft ? 1.0 : -1.0;
}

- (void)stopUpdates {
    [self.motion stopDeviceMotionUpdates];
    [self.retry invalidate];
    self.retry = nil;
}

- (void)scheduleRetry {
    if (self.retry || !self.enabled) return;
    __weak typeof(self) weakSelf = self;
    self.retry = [NSTimer scheduledTimerWithTimeInterval:2.0 repeats:NO block:^(NSTimer *timer) {
        (void)timer;
        NCLRGyro *strongSelf = weakSelf;
        if (!strongSelf) return;
        strongSelf.retry = nil;
        [strongSelf attach];
    }];
}

- (void)attach {
    if (!self.enabled) return;
    if (UIApplication.sharedApplication.applicationState != UIApplicationStateActive) return;
    if (!self.motion) {
        self.motion = [CMMotionManager new];
    }
    if (self.motion.deviceMotionActive) return;
    if (!self.motion.deviceMotionAvailable) {
        [self scheduleRetry];
        return;
    }
    self.motion.deviceMotionUpdateInterval = 1.0 / 120.0;
    __block NSTimeInterval previous = 0;
    __block double smoothYaw = 0.0;
    __block double smoothPitch = 0.0;
    __weak typeof(self) weakSelf = self;
    [self.motion startDeviceMotionUpdatesToQueue:self.queue
                                     withHandler:^(CMDeviceMotion *sample, NSError *error) {
        NCLRGyro *strongSelf = weakSelf;
        if (error || !sample || !strongSelf || !strongSelf.enabled) {
            previous = 0;
            smoothYaw = smoothPitch = 0.0;
            if (error) {
                dispatch_async(dispatch_get_main_queue(), ^{
                    [NCLRGyro.shared stopUpdates];
                    [NCLRGyro.shared scheduleRetry];
                });
            }
            return;
        }
        NSTimeInterval elapsed = previous > 0 ? sample.timestamp - previous : 0;
        if (elapsed <= 0 || elapsed > 0.1) {
            // The first sample only seeds the clock; a long gap resets the
            // filter. Keeping the timestamp here is what lets the next sample
            // produce motion: writing 0 back would make every frame look like
            // a first frame and discard the gyro forever.
            previous = sample.timestamp;
            smoothYaw = smoothPitch = 0.0;
            return;
        }
        previous = sample.timestamp;
        double direction = strongSelf.direction;
        double yawRate = sample.rotationRate.x;
        double pitchRate = sample.rotationRate.y;
        // Follow quick turns closely, while settling sensor noise when still.
        double speed = hypot(yawRate, pitchRate);
        double alpha = fmin(0.82, 0.18 + speed * 0.22);
        smoothYaw += alpha * (yawRate - smoothYaw);
        smoothPitch += alpha * (pitchRate - smoothPitch);
        const double deadzone = 0.006;
        double yaw = fabs(smoothYaw) < deadzone ? 0.0 : smoothYaw;
        double pitch = fabs(smoothPitch) < deadzone ? 0.0 : smoothPitch;
        const double radiansToMouseUnits = 180.0 / (M_PI * 0.15);
        if (yaw || pitch) {
            CGFloat sensitivity = strongSelf.sensitivity;
            double scale = direction * elapsed * sensitivity * radiansToMouseUnits;
            double dx = (strongSelf.invertX ? -yaw : yaw) * scale;
            double dy = (strongSelf.invertY ? -pitch : pitch) * scale;
            const double maxStep = 24.0;
            dx = fmax(-maxStep, fmin(maxStep, dx));
            dy = fmax(-maxStep, fmin(maxStep, dy));
            horizon_ios_add_motion(dx, dy);
        }
    }];
}
@end

static void NCLRRunOnMain(dispatch_block_t block) {
    if (NSThread.isMainThread) {
        block();
    } else {
        dispatch_async(dispatch_get_main_queue(), block);
    }
}

// Raw reports can arrive at the mouse's polling rate (up to 1 kHz). They are
// merged here and sent to the engine once per displayed frame, so the main
// queue is not flooded and the view turns evenly.
static os_unfair_lock NCLRMotionLock = OS_UNFAIR_LOCK_INIT;
static float NCLRMotionDX = 0.0f;
static float NCLRMotionDY = 0.0f;
static bool NCLRMotionFlushScheduled = false;
// The motion path reads these mirrors of the launcher input preferences.
static BOOL NCLRMouseInvertX = NO;
static BOOL NCLRMouseInvertY = NO;
static BOOL NCLRMouseSwapAxes = NO;
static CGFloat NCLRMouseSensitivity = 1.5;
/// Touch settings' "drag" mode, mirrored here for the hardware input class
/// before `NCLRKeymap` is declared.
static BOOL NCLRVirtualMouseMode = NO;
/// The controller family the shell detected (0 unknown, 1 Xbox, 2 PlayStation,
/// 3 Nintendo): the engine's glyphs and a Nintendo pad's letter decoding read
/// it through `horizon_ios_gamepad_style`.
static int NCLRGamepadStyle = 0;

/// A window that resigned key stops the engine's mouse-look events until it
/// becomes key again. iOS can leave the game window resigned with nothing
/// taking its place after system UI or returning from the background, so a
/// visible window is made key when no window holds the key.
static UIView *NCLRFindGameView(UIView *root);
static UIWindow *NCLRGameWindow(void);
static void NCLREnsureGameViewInteractive(void);

static void NCLRRestoreVisibleKeyWindow(void) {
    UIWindow *candidate = nil;
    BOOL anyKey = NO;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (window.hidden || window.alpha < 0.01) continue;
            if (window.isKeyWindow) anyKey = YES;
            if (!candidate) candidate = window;
        }
    }
    if (!anyKey && candidate) {
        [candidate makeKeyWindow];
    }
}

// The system pointer's position in drawable pixels, or (-1, -1) before the
// first report. The game's menu cursor follows it so clicks land under the
// visible pointer instead of a virtual cursor drifting from it.
static CGPoint NCLRPointerPixel = {-1.0, -1.0};

// Whether UIKit currently hides the system pointer. This is true only while
// iPadOS really holds the pointer lock (UIPointerLockState.isLocked). Hiding
// the pointer for a lock the system never granted leaves the game with neither
// deltas (GCMouse reports none unless the pointer is locked) nor an absolute
// pointer to fall back on, which is how camera look died until a click.
static BOOL NCLRSystemPointerHidden = NO;

// The game owns the pointer (and draws its own cursor) only while the engine
// runs; the launcher needs the system pointer back the moment it stops.
static void NCLRNotePointerAtPixel(CGPoint pixel);

// The game draws its own crosshair, and a captured pointer means the player is
// turning the camera. Hide the system arrow only while the lock is really held,
// and restore it whenever the game releases the pointer or iPadOS drops the
// lock, so menus and the unlocked fallback keep a usable cursor.
@interface NCLRHiddenPointerDelegate : NSObject <UIPointerInteractionDelegate>
@end

@implementation NCLRHiddenPointerDelegate
- (UIPointerRegion *)pointerInteraction:(UIPointerInteraction *)interaction
                        regionForRequest:(UIPointerRegionRequest *)request
                           defaultRegion:(UIPointerRegion *)defaultRegion {
    UIView *view = interaction.view;
    // The interaction lives on the game's own view now, so the reported point
    // is already in that view's coordinate space: only the view's scale stands
    // between it and the drawable pixels the game counts in.
    CGFloat scale = view.contentScaleFactor > 0.0 ? view.contentScaleFactor : 1.0;
    CGPoint point = request.location;
    NCLRNotePointerAtPixel(CGPointMake(point.x * scale, point.y * scale));
    static BOOL logged;
    if (!logged) {
        logged = YES;
        NCLRLog(@"pointer: UIPointerInteraction reports positions");
    }
    return defaultRegion;
}

- (UIPointerStyle *)pointerInteraction:(UIPointerInteraction *)interaction
                         styleForRegion:(UIPointerRegion *)region {
    (void)interaction;
    (void)region;
    return NCLRSystemPointerHidden ? [UIPointerStyle hiddenPointerStyle] : nil;
}

/// `UIPointerInteraction` only asks for a region when UIKit needs one, so motion
/// inside a single region can go unreported and the menu cursor then sits still.
/// The hover recognizer reports every move; that is what the game's cursor follows
/// in menus.
- (void)hovered:(UIHoverGestureRecognizer *)recognizer {
    UIView *view = recognizer.view;
    if (!view) return;
    CGPoint point = [recognizer locationInView:view];
    CGFloat scale = view.contentScaleFactor > 0.0 ? view.contentScaleFactor : 1.0;
    NCLRNotePointerAtPixel(CGPointMake(point.x * scale, point.y * scale));
    static BOOL logged;
    if (!logged) {
        logged = YES;
        NCLRLog(@"pointer: UIHoverGestureRecognizer reports positions");
    }
}
@end

/// Apple's GameController names the face buttons by the letters printed on
/// them, while Horizon's `PadState` counts their places (South is the bottom
/// button, East the right one). A Nintendo pad prints A on the right and B at
/// the bottom, so its labels have to be turned into places here; every other
/// family already has A/Cross at the bottom.
static BOOL NCLRGamepadUsesNintendoLayout(GCController *pad) {
    if (!pad) return NO;
    NSString *text = [NSString stringWithFormat:@"%@ %@",
        pad.vendorName ?: @"", pad.productCategory ?: @""].lowercaseString;
    return [text containsString:@"nintendo"] || [text containsString:@"switch"] ||
           [text containsString:@"joy-con"] || [text containsString:@"joycon"];
}

/// The engine's glyph family for a controller: 1 Xbox, 2 PlayStation,
/// 3 Nintendo, 0 unknown/auto. The names are the ones GameController reports;
/// a pad it does not name stays Xbox, which is also Horizon's fallback.
static int NCLRGamepadStyleOf(GCController *pad) {
    if (!pad) return 0;
    NSString *text = [NSString stringWithFormat:@"%@ %@",
        pad.vendorName ?: @"", pad.productCategory ?: @""].lowercaseString;
    if ([text containsString:@"nintendo"] || [text containsString:@"switch"] ||
        [text containsString:@"joy-con"] || [text containsString:@"joycon"]) {
        return 3;
    }
    if ([text containsString:@"playstation"] || [text containsString:@"dualshock"] ||
        [text containsString:@"dualsense"] || [text containsString:@"sony"] ||
        [text containsString:@"ps4"] || [text containsString:@"ps5"]) {
        return 2;
    }
    return 1;
}

@interface NCLRVirtualMouse : NSObject <UIGestureRecognizerDelegate>
@property (nonatomic, strong) NSTimer *attachTimer;
/// The game's window and winit view. The recognizer lives on the window so it
/// still sees a finger even when the game view's own touch delivery is the
/// thing that is broken; coordinates are taken in the view's space.
@property (nonatomic, weak) UIWindow *hostWindow;
@property (nonatomic, weak) UIView *gameView;
@property (nonatomic, strong) UIPanGestureRecognizer *pan;
/// This drag is turning the view: the engine must not turn it again from the
/// same finger.
@property (nonatomic, assign) BOOL cameraDrag;
+ (instancetype)shared;
- (void)start;
- (void)stop;
- (void)attach;
- (void)refresh;
- (CGFloat)pixelScaleForView:(UIView *)view;
@end

/// `UIGestureRecognizer.state` is readonly to clients but its setter is how a
/// custom recognizer enters Began/Changed/Ended. Declare it so the compiler
/// does not reject the assignment.
@interface UIGestureRecognizer (NCLRTouchState)
- (void)setState:(UIGestureRecognizerState)state;
@end

/// iOS 16 and later are the versions where winit's view can render without
/// receiving touches (17/18 are the confirmed cases; newer releases inherit
/// the same scene/key-window rules). The window-level forwarder is installed
/// from iOS 16 on, and it cancels the view's copy so a device where winit
/// still works does not get the finger twice.
static BOOL NCLRNeedsTouchBridge(void) {
    static NSInteger major;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        major = NSProcessInfo.processInfo.operatingSystemVersion.majorVersion;
    });
    return major >= 16;
}

/// iOS 17/18 do not deliver touches to winit's view on some devices (the
/// surface renders, but nothing responds). This recognizer lives on the game's
/// window instead: it takes every finger, cancels the view's copy and injects
/// a synthetic `WindowEvent::Touch` through `horizon_ios_touch`, the same event
/// the engine's touch layer already understands. UIKit overlays such as the
/// shell's IME text view are left alone.
@interface NCLRTouchForwarder : UIGestureRecognizer <UIGestureRecognizerDelegate>
@property (nonatomic, weak) UIView *gameView;
@property (nonatomic, assign) NSInteger activeCount;
/// The synthetic ids still down. UIKit can drop the end of a finger (a system
/// edge gesture, a call banner, the recognizer being reset); every one of them
/// must be cancelled or the engine keeps the touch contact's hold (mining a
/// block forever) after the finger has gone.
@property (nonatomic, strong) NSMutableSet<NSNumber *> *activeTouches;
- (void)forwardTouches:(NSSet<UITouch *> *)touches phase:(NSInteger)phase;
- (void)cancelActiveTouches;
@end

@implementation NCLRTouchForwarder
- (NSMutableSet<NSNumber *> *)activeTouches {
    if (!_activeTouches) _activeTouches = [NSMutableSet set];
    return _activeTouches;
}

- (void)forwardTouches:(NSSet<UITouch *> *)touches phase:(NSInteger)phase {
    UIView *view = self.gameView;
    if (!view) return;
    UIScreen *screen = view.window.screen ?: UIScreen.mainScreen;
    CGFloat scale = screen.scale > 0.0 ? screen.scale : 1.0;
    for (UITouch *touch in touches) {
        CGPoint point = [touch locationInView:view];
        // Winit's real touches use the UITouch pointer as their id. The high
        // bit keeps the synthetic ids apart from the cancellation events the
        // canceled view still sends for the same pointers.
        uint64_t touch_id = 0x8000000000000000ULL | (uint64_t)(uintptr_t)touch;
        NSNumber *key = @((uintptr_t)touch);
        if (phase == 0) {
            [self.activeTouches addObject:key];
        } else if (phase == 2 || phase == 3) {
            [self.activeTouches removeObject:key];
        }
        horizon_ios_touch(touch_id, phase, point.x * scale, point.y * scale);
    }
}

- (void)cancelActiveTouches {
    for (NSNumber *key in self.activeTouches) {
        uint64_t touch_id = 0x8000000000000000ULL | (uint64_t)key.unsignedLongLongValue;
        horizon_ios_touch(touch_id, 3, 0.0, 0.0);
    }
    [self.activeTouches removeAllObjects];
    self.activeCount = 0;
}

- (void)touchesBegan:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self forwardTouches:touches phase:0];
    self.activeCount += (NSInteger)touches.count;
    [self setState:self.state == UIGestureRecognizerStatePossible
        ? UIGestureRecognizerStateBegan
        : UIGestureRecognizerStateChanged];
}

- (void)touchesMoved:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self forwardTouches:touches phase:1];
    [self setState:UIGestureRecognizerStateChanged];
}

- (void)touchesEnded:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self forwardTouches:touches phase:2];
    self.activeCount -= (NSInteger)touches.count;
    if (self.activeCount <= 0) {
        self.activeCount = 0;
        [self setState:UIGestureRecognizerStateEnded];
    }
}

- (void)touchesCancelled:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self forwardTouches:touches phase:3];
    self.activeCount -= (NSInteger)touches.count;
    if (self.activeCount <= 0) {
        self.activeCount = 0;
        [self setState:UIGestureRecognizerStateCancelled];
    }
}

- (void)reset {
    // Every forwarded finger must be cancelled: a hold (mining, eating) that
    // never saw its end would otherwise keep the button down after the finger
    // is gone. UIKit calls this when the recognizer ends or is torn down.
    [self cancelActiveTouches];
    [super reset];
}

- (BOOL)gestureRecognizer:(UIGestureRecognizer *)gestureRecognizer
       shouldReceiveTouch:(UITouch *)touch {
    (void)gestureRecognizer;
    if ([touch.view isKindOfClass:UITextView.class]) return NO;
    if ([touch.view isKindOfClass:UITextField.class]) return NO;
    return YES;
}

- (BOOL)gestureRecognizer:(UIGestureRecognizer *)gestureRecognizer
    shouldRecognizeSimultaneouslyWithGestureRecognizer:(UIGestureRecognizer *)other {
    (void)gestureRecognizer;
    (void)other;
    return YES;
}
@end

@interface NCLRHardwareInput : NSObject
@property (nonatomic, strong) GCKeyboard *keyboard;
@property (nonatomic, strong) GCMouse *mouse;
@property (nonatomic, strong) NSMutableSet<NSNumber *> *keysDown;
@property (nonatomic, assign) BOOL capsLock;
@property (nonatomic, assign) BOOL cursorReady;
@property (nonatomic, assign) CGPoint cursor;
@property (nonatomic, assign) CGSize cursorBounds;
@property (nonatomic, assign) BOOL running;
@property (nonatomic, strong) NSTimer *watchdog;
@property (nonatomic, assign) NSInteger keyboardMissTicks;
@property (nonatomic, assign) NSInteger mouseMissTicks;
@property (nonatomic, strong) UIPointerInteraction *pointerHiding;
@property (nonatomic, weak) UIView *pointerHidingView;
@property (nonatomic, strong) UIHoverGestureRecognizer *pointerHover;
@property (nonatomic, assign) BOOL pointerHidden;
@property (nonatomic, assign) BOOL lockDesired;
@property (nonatomic, assign) BOOL lockHeld;
@property (nonatomic, assign) BOOL leftDown;
@property (nonatomic, assign) BOOL rightDown;
@property (nonatomic, assign) BOOL middleDown;
@property (nonatomic, assign) BOOL leftLockout;
@property (nonatomic, assign) BOOL rightLockout;
@property (nonatomic, assign) BOOL middleLockout;
@property (nonatomic, assign) CGPoint lastAbsolutePixel;
@property (nonatomic, assign) BOOL hasAbsolutePixel;
@property (nonatomic, assign) NSTimeInterval lastAbsoluteTime;
@property (nonatomic, strong) NSTimer *buttonWatch;
@property (nonatomic, strong) NSTimer *gamepadWatch;
@property (nonatomic, strong) GCController *controller;
/// Buttons pressed and released between two 60 Hz polls, as a bit set: a tap
/// shorter than a frame would otherwise never reach the game.
@property (nonatomic, assign) uint32_t gamepadTapMask;
/// When the mouse last reported movement or a button: a `GCMouse` that has
/// never done either is not evidence that a pointer is attached.
@property (nonatomic, assign) NSTimeInterval lastMouseActivity;
/// The iOS 17/18 window-level touch bridge, when it is installed.
@property (nonatomic, strong) NCLRTouchForwarder *touchForwarder;
@property (nonatomic, weak) UIWindow *touchForwarderWindow;
@property (nonatomic, assign) BOOL touchBridgeLogged;
/// A real mouse has reported at least once this session. `GCMouse.mice` can
/// stay empty on iPhone, so after the first report `GCMouse.current` is
/// trusted to keep the same mouse across pauses.
@property (nonatomic, assign) BOOL sawMouseEvent;
/// A mouse the system actually reports (listed, or it produced a report). The
/// game draws its own cursor dot now, so this one hides the system pointer.
@property (nonatomic, assign) BOOL realMouse;
+ (instancetype)shared;
- (void)start;
- (void)stop;
- (void)applyMotionDX:(float)deltaX dy:(float)deltaY;
- (void)notePointerAtPixel:(CGPoint)pixel;
- (void)setButton:(int)button down:(BOOL)down;
- (void)reconcileButtons;
- (void)reconcileButton:(int)button pressed:(BOOL)pressed lockout:(BOOL *)lockout;
- (void)releaseAllButtons;
- (void)refreshPointerLock;
- (void)requestPointerLock;
- (void)updateLockState;
- (void)syncSystemPointerHidden;
- (void)ensureHoverForView:(UIView *)view;
- (void)installGamepadHandlersForPad:(GCController *)pad;
- (void)clearGamepadHandlers;
- (void)ensureTouchBridge;
- (void)removeTouchBridge;
- (void)bindTap:(GCControllerButtonInput *)button bit:(uint32_t)bit;
- (void)noteMouseActivity;
@end

@implementation NCLRHardwareInput
+ (instancetype)shared {
    static NCLRHardwareInput *input;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ input = [[NCLRHardwareInput alloc] init]; });
    return input;
}

- (instancetype)init {
    self = [super init];
    if (self) {
        _keysDown = [NSMutableSet set];
        _lastAbsolutePixel = CGPointMake(-1.0, -1.0);
    }
    return self;
}

- (void)start {
    if (self.running) return;
    self.running = YES;
    NCLRPointerLockWanted = YES;
    self.gamepadTapMask = 0;
    NCLRGamepadStyle = 0;
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:GCKeyboardDidConnectNotification object:nil];
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:GCKeyboardDidDisconnectNotification object:nil];
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:GCMouseDidConnectNotification object:nil];
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:GCMouseDidDisconnectNotification object:nil];
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:UIApplicationDidBecomeActiveNotification object:nil];
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:UIApplicationWillResignActiveNotification object:nil];
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:UIApplicationDidEnterBackgroundNotification object:nil];
    // iPadOS grants and drops the pointer lock on its own (a system gesture, a
    // scene that stops qualifying, Escape): watch the real state instead of
    // assuming the lock follows our preference.
    [center addObserver:self selector:@selector(pointerLockStateChanged:)
                   name:UIPointerLockStateDidChangeNotification object:nil];
    [center addObserver:self selector:@selector(windowBecameKey:)
                   name:UIWindowDidBecomeKeyNotification object:nil];
    // UIKit can drop a device's handlers while the app is in the background or
    // while the system keyboard takes over. A slow tick reinstalls them even
    // when no connect notification arrives.
    self.watchdog = [NSTimer timerWithTimeInterval:1.0
                                            target:self
                                          selector:@selector(watchdogTick:)
                                          userInfo:nil
                                           repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:self.watchdog forMode:NSRunLoopCommonModes];
    // A click can change the pointer path mid-press (granting or dropping the
    // lock), and the system swallows the release with it; GameController gives
    // us no second edge. Poll the buttons so a lost release cannot leave the
    // game attacking forever; real edges still arrive first and are deduped.
    self.buttonWatch = [NSTimer timerWithTimeInterval:0.1
                                               target:self
                                             selector:@selector(buttonWatchTick:)
                                             userInfo:nil
                                              repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:self.buttonWatch forMode:NSRunLoopCommonModes];
    // A controller is read every frame: GCController exposes state, not a
    // stream of edges like GCMouse, and the engine's pad handling wants the
    // current sticks and buttons each frame.
    [center addObserver:self selector:@selector(gamepadsChanged:)
                   name:GCControllerDidConnectNotification object:nil];
    [center addObserver:self selector:@selector(gamepadsChanged:)
                   name:GCControllerDidDisconnectNotification object:nil];
    [GCController startWirelessControllerDiscoveryWithCompletionHandler:nil];
    self.gamepadWatch = [NSTimer timerWithTimeInterval:1.0 / 60.0
                                                target:self
                                              selector:@selector(pollGamepad:)
                                              userInfo:nil
                                               repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:self.gamepadWatch forMode:NSRunLoopCommonModes];
    [self pollGamepad:nil];
    [self refreshDevices];
    [NCLRVirtualMouse.shared start];
}

- (void)gamepadsChanged:(NSNotification *)note {
    (void)note;
    [self pollGamepad:nil];
    // A controller is an input device like the mouse: its arrival takes the
    // on-screen key mappings away, its removal brings them back.
    [self refreshDevices];
}

/// Reads the active pad every frame. `PadState` counts button *places*, so a
/// Nintendo pad's printed letters are translated to places here; triggers go
/// over as their full analog values and the game applies its own
/// `triggerThreshold`, so lowering or raising it (or moving attack/use to a
/// trigger) behaves exactly like a desktop pad.
- (void)pollGamepad:(NSTimer *)timer {
    (void)timer;
    // Keep the pad already in use while it is still connected: a second
    // controller arriving must not take the first one's place mid-game.
    GCController *pad = self.controller;
    if (!pad || ![GCController.controllers containsObject:pad]) {
        pad = GCController.current;
    }
    if (!pad) {
        pad = GCController.controllers.firstObject;
    }
    if (pad != self.controller) {
        // Handlers belong to the old pad's buttons; detach before the switch.
        [self clearGamepadHandlers];
        self.controller = pad;
        self.gamepadTapMask = 0;
        NCLRGamepadStyle = NCLRGamepadStyleOf(pad);
        horizon_ios_gamepad_style(NCLRGamepadStyle);
        horizon_ios_gamepad_connected(pad != nil ? 1 : 0);
        if (pad) {
            // Handlers run on the main queue, like the poll timer, so the tap
            // latch needs no locking.
            pad.handlerQueue = dispatch_get_main_queue();
            [self installGamepadHandlersForPad:pad];
            NCLRLog(@"gamepad: %@ / %@ style=%d", pad.vendorName ?: @"?",
                    pad.productCategory ?: @"?", NCLRGamepadStyle);
        } else {
            NCLRLog(@"gamepad: disconnected");
        }
        // A controller is an input device like the mouse: its arrival takes the
        // on-screen key mappings away, its removal brings them back.
        [self refreshDevices];
    }
    GCExtendedGamepad *gamepad = pad.extendedGamepad;
    if (!gamepad) {
        self.gamepadTapMask = 0;
        horizon_ios_gamepad(0, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f);
        return;
    }
    // A tap shorter than this 60 Hz poll is caught by the button handlers and
    // held for exactly one frame, so quick jumps/sneaks are not lost.
    uint32_t buttons = self.gamepadTapMask;
    self.gamepadTapMask = 0;
    BOOL nintendo = NCLRGamepadUsesNintendoLayout(pad);
    // South is the bottom face button, East the right one (Button::ALL order).
    // On a Nintendo pad the printed A is on the right and B at the bottom.
    if (nintendo) {
        if (gamepad.buttonB.isPressed) buttons |= 1u << 0;
        if (gamepad.buttonA.isPressed) buttons |= 1u << 1;
        if (gamepad.buttonY.isPressed) buttons |= 1u << 2;
        if (gamepad.buttonX.isPressed) buttons |= 1u << 3;
    } else {
        if (gamepad.buttonA.isPressed) buttons |= 1u << 0;
        if (gamepad.buttonB.isPressed) buttons |= 1u << 1;
        if (gamepad.buttonX.isPressed) buttons |= 1u << 2;
        if (gamepad.buttonY.isPressed) buttons |= 1u << 3;
    }
    if (gamepad.leftShoulder.isPressed) buttons |= 1u << 4;
    if (gamepad.rightShoulder.isPressed) buttons |= 1u << 5;
    // Triggers stay analog: their bit is the engine's to set at its own
    // threshold. Sending a hardcoded bit here made the game's
    // triggerThreshold setting (and any trigger rebinding) disagree with it.
    float leftTrigger = (float)gamepad.leftTrigger.value;
    float rightTrigger = (float)gamepad.rightTrigger.value;
    if (!isfinite(leftTrigger) || leftTrigger < 0.0f) leftTrigger = 0.0f;
    if (!isfinite(rightTrigger) || rightTrigger < 0.0f) rightTrigger = 0.0f;
    if (leftTrigger > 1.0f) leftTrigger = 1.0f;
    if (rightTrigger > 1.0f) rightTrigger = 1.0f;
    if (gamepad.buttonOptions.isPressed) buttons |= 1u << 8;
    if (gamepad.buttonMenu.isPressed) buttons |= 1u << 9;
    if (gamepad.leftThumbstickButton.isPressed) buttons |= 1u << 10;
    if (gamepad.rightThumbstickButton.isPressed) buttons |= 1u << 11;
    if (gamepad.dpad.up.isPressed) buttons |= 1u << 12;
    if (gamepad.dpad.down.isPressed) buttons |= 1u << 13;
    if (gamepad.dpad.left.isPressed) buttons |= 1u << 14;
    if (gamepad.dpad.right.isPressed) buttons |= 1u << 15;
    horizon_ios_gamepad(buttons,
                        (float)gamepad.leftThumbstick.xAxis.value,
                        (float)gamepad.leftThumbstick.yAxis.value,
                        (float)gamepad.rightThumbstick.xAxis.value,
                        (float)gamepad.rightThumbstick.yAxis.value,
                        leftTrigger,
                        rightTrigger);
}

/// One button's press latches its `PadState` bit until the next poll. Releases
/// need no latch: the polled state already says the button is up.
- (void)bindTap:(GCControllerButtonInput *)button bit:(uint32_t)bit {
    if (!button) return;
    __weak typeof(self) weakSelf = self;
    button.pressedChangedHandler = ^(GCControllerButtonInput *input, float value, BOOL pressed) {
        (void)input; (void)value;
        if (!pressed) return;
        NCLRHardwareInput *strongSelf = weakSelf;
        if (strongSelf) strongSelf.gamepadTapMask |= bit;
    };
}

- (void)installGamepadHandlersForPad:(GCController *)pad {
    GCExtendedGamepad *gamepad = pad.extendedGamepad;
    if (!gamepad) return;
    BOOL nintendo = NCLRGamepadUsesNintendoLayout(pad);
    [self bindTap:gamepad.buttonA bit:(nintendo ? 1u << 1 : 1u << 0)];
    [self bindTap:gamepad.buttonB bit:(nintendo ? 1u << 0 : 1u << 1)];
    [self bindTap:gamepad.buttonX bit:(nintendo ? 1u << 3 : 1u << 2)];
    [self bindTap:gamepad.buttonY bit:(nintendo ? 1u << 2 : 1u << 3)];
    [self bindTap:gamepad.leftShoulder bit:1u << 4];
    [self bindTap:gamepad.rightShoulder bit:1u << 5];
    [self bindTap:gamepad.buttonOptions bit:1u << 8];
    [self bindTap:gamepad.buttonMenu bit:1u << 9];
    [self bindTap:gamepad.leftThumbstickButton bit:1u << 10];
    [self bindTap:gamepad.rightThumbstickButton bit:1u << 11];
    [self bindTap:gamepad.dpad.up bit:1u << 12];
    [self bindTap:gamepad.dpad.down bit:1u << 13];
    [self bindTap:gamepad.dpad.left bit:1u << 14];
    [self bindTap:gamepad.dpad.right bit:1u << 15];
}

- (void)clearGamepadHandlers {
    GCExtendedGamepad *gamepad = self.controller.extendedGamepad;
    if (!gamepad) return;
    gamepad.buttonA.pressedChangedHandler = nil;
    gamepad.buttonB.pressedChangedHandler = nil;
    gamepad.buttonX.pressedChangedHandler = nil;
    gamepad.buttonY.pressedChangedHandler = nil;
    gamepad.leftShoulder.pressedChangedHandler = nil;
    gamepad.rightShoulder.pressedChangedHandler = nil;
    gamepad.buttonOptions.pressedChangedHandler = nil;
    gamepad.buttonMenu.pressedChangedHandler = nil;
    gamepad.leftThumbstickButton.pressedChangedHandler = nil;
    gamepad.rightThumbstickButton.pressedChangedHandler = nil;
    gamepad.dpad.up.pressedChangedHandler = nil;
    gamepad.dpad.down.pressedChangedHandler = nil;
    gamepad.dpad.left.pressedChangedHandler = nil;
    gamepad.dpad.right.pressedChangedHandler = nil;
}

- (void)stop {
    if (!self.running) return;
    self.running = NO;
    // The launcher takes the pointer back: ask iPadOS to release the lock the
    // game held, before the pointer interaction is torn down.
    NCLRPointerLockWanted = NO;
    self.lockDesired = NO;
    [self requestPointerLock];
    [self.watchdog invalidate];
    self.watchdog = nil;
    [self.buttonWatch invalidate];
    self.buttonWatch = nil;
    [self.gamepadWatch invalidate];
    self.gamepadWatch = nil;
    [GCController stopWirelessControllerDiscovery];
    [self clearGamepadHandlers];
    self.controller = nil;
    self.gamepadTapMask = 0;
    horizon_ios_gamepad_connected(0);
    horizon_ios_gamepad_style(0);
    NCLRGamepadStyle = 0;
    horizon_ios_gamepad(0, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f);
    [NSNotificationCenter.defaultCenter removeObserver:self];
    NCLRSystemPointerHidden = NO;
    [self detachKeyboard:YES];
    [self detachMouse];
    self.sawMouseEvent = NO;
    self.lastMouseActivity = 0.0;
    if (self.pointerHiding) {
        [self.pointerHidingView removeInteraction:self.pointerHiding];
    }
    self.pointerHiding = nil;
    self.pointerHidingView = nil;
    if (self.pointerHover) {
        [self.pointerHover.view removeGestureRecognizer:self.pointerHover];
        self.pointerHover = nil;
    }
    [self removeTouchBridge];
    [NCLRVirtualMouse.shared stop];
    horizon_ios_set_hardware_input(0, 0);
    self.cursorReady = NO;
}

- (void)devicesChanged:(NSNotification *)note {
    if ([note.name isEqualToString:UIApplicationWillResignActiveNotification] ||
        [note.name isEqualToString:UIApplicationDidEnterBackgroundNotification]) {
        // Leaving the app is another place a release never arrives; the game
        // must not keep mining behind the launcher. A virtual-mouse look must
        // not stay latched either.
        [self releaseAllButtons];
        horizon_ios_set_virtual_mouse(0);
    }
    __weak typeof(self) weakSelf = self;
    NCLRRunOnMain(^{ [weakSelf refreshDevices]; });
}

- (void)watchdogTick:(NSTimer *)timer {
    (void)timer;
    [self refreshDevices];
}

- (void)removeTouchBridge {
    if (self.touchForwarder) {
        // A finger still down when the bridge goes away (Quit Game, the window
        // being replaced) would otherwise stay held in the engine: cancel it
        // first, then remove the recognizer.
        [self.touchForwarder cancelActiveTouches];
        [self.touchForwarder.view removeGestureRecognizer:self.touchForwarder];
        self.touchForwarder = nil;
    }
    self.touchForwarderWindow = nil;
}

/// Puts the iOS 17/18 touch bridge on the game's window. Called from the
/// device watchdog and the key-window notification, so a window created late
/// or recreated after Quit Game gets it without a relaunch.
- (void)ensureTouchBridge {
    if (!NCLRNeedsTouchBridge()) return;
    UIWindow *window = NCLRGameWindow();
    if (!window) return;
    UIView *game = NCLRFindGameView(window);
    if (!game) game = window.rootViewController.view ?: window;
    window.userInteractionEnabled = YES;
    if (self.touchForwarder && self.touchForwarderWindow == window &&
        self.touchForwarder.view == window) {
        self.touchForwarder.gameView = game;
        return;
    }
    [self removeTouchBridge];
    NCLRTouchForwarder *forwarder =
        [[NCLRTouchForwarder alloc] initWithTarget:nil action:nil];
    forwarder.gameView = game;
    forwarder.cancelsTouchesInView = YES;
    // Delay the view's own copy until this recognizer fails, and it never
    // fails: it enters Began on the first touch. Without the delay the winit
    // view also got `touchesBegan` before the cancellation arrived, so one tap
    // was delivered twice (the "连点" double tap on buttons and the hotbar).
    forwarder.delaysTouchesBegan = YES;
    forwarder.delaysTouchesEnded = NO;
    forwarder.delegate = forwarder;
    [window addGestureRecognizer:forwarder];
    self.touchForwarder = forwarder;
    self.touchForwarderWindow = window;
    if (!self.touchBridgeLogged) {
        self.touchBridgeLogged = YES;
        NCLRLog(@"touch bridge: iOS %ld window=%@ view=%@",
                (long)NSProcessInfo.processInfo.operatingSystemVersion.majorVersion,
                NSStringFromClass(window.class), NSStringFromClass(game.class));
    }
}

- (void)refreshDevices {
    NCLRRestoreVisibleKeyWindow();
    NCLREnsureGameViewInteractive();
    // iOS 17/18: the window's own touch forwarder is the path that actually
    // reaches the game when winit's view does not.
    [self ensureTouchBridge];
    // Another path to the pad: the device watchdog runs even when the pad's
    // own timer is delayed by a long frame or a screen transition.
    [NCLRVirtualMouse.shared attach];
    GCKeyboard *keyboard = GCKeyboard.coalescedKeyboard;
    // `GCMouse.current` can name a mouse the system has no real reports for
    // (iOS 17/18 on iPhone reports one in some configurations), so it only
    // *counts* as a pointer once it produced a report. It still has to be
    // attached before then: on iPhone `GCMouse.mice` can stay empty while
    // current is the real device, and waiting for a first report meant its
    // handlers were never installed — the mouse moved the view through hover
    // only, its left/right buttons did nothing and the game's cursor trailed
    // the system pointer.
    GCMouse *listedMouse = GCMouse.mice.firstObject;
    BOOL realMouse = listedMouse != nil || self.sawMouseEvent;
    self.realMouse = realMouse;
    GCMouse *mouse = listedMouse ?: GCMouse.current;
    self.keyboardMissTicks = keyboard ? 0 : self.keyboardMissTicks + 1;
    self.mouseMissTicks = mouse ? 0 : self.mouseMissTicks + 1;
    // A Bluetooth device can briefly drop off GameController while it rekeys.
    // Keep the last device and its handlers for a few watchdog ticks so a
    // transient miss does not flap the touch controls or the mouse capture.
    GCKeyboard *wantedKeyboard = keyboard ?: (self.keyboardMissTicks >= 3 ? nil : self.keyboard);
    GCMouse *wantedMouse = mouse ?: (self.mouseMissTicks >= 3 ? nil : self.mouse);
    if (wantedKeyboard != self.keyboard ||
        (wantedKeyboard && wantedKeyboard.keyboardInput.keyChangedHandler == nil)) {
        [self detachKeyboard:YES];
        self.keyboard = wantedKeyboard;
        [self attachKeyboard:wantedKeyboard];
    }
    if (wantedMouse != self.mouse ||
        (wantedMouse && wantedMouse.mouseInput.mouseMovedHandler == nil)) {
        [self detachMouse];
        self.mouse = wantedMouse;
        [self attachMouse:wantedMouse];
    }
    BOOL hasKeyboard = self.keyboard != nil;
    BOOL hasMouse = realMouse;
    // Touch must survive a hardware keyboard *and* a mouse. An iPad with a
    // Smart/Magic Keyboard or a trackpad reports a GCMouse, and the old rule
    // ("a mouse removes the touch UI") then ignored every finger: that is the
    // iOS 17/18 "the game starts, the screen does nothing" report. The
    // virtual-mouse setting is a drag recognizer, not a pointer device, so it
    // leaves the game's on-screen mapping visible as well. Only a controller
    // owns its own UI and takes the touch layer away.
    BOOL controller = self.controller != nil;
    horizon_ios_set_hardware_input(controller ? 1 : 0, hasMouse ? 1 : 0);
    if (hasKeyboard || realMouse) {
        horizon_ios_note_keyboard_mouse();
    }
    (void)hasKeyboard;
    [self refreshPointerLock];
    [self syncSystemPointerHidden];
    [self reconcileButtons];
}

/// Whether `view` is the view winit draws the game into (`WinitView`). The app
/// keeps a launcher window beside the game's; pointer positions are only
/// meaningful in the game's own view, and taking them from the other window is
/// an offset between the system pointer and the game's cursor.
static BOOL NCLRIsGameView(UIView *view) {
    if (!view) return NO;
    return [NSStringFromClass(view.class) containsString:@"Winit"];
}

/// The winit view below `root`, if any: its space is the one the engine counts
/// pointer positions in, so the virtual-mouse pad belongs on it.
static UIView *NCLRFindGameView(UIView *root) {
    if (!root) return nil;
    if (NCLRIsGameView(root)) return root;
    for (UIView *subview in root.subviews) {
        UIView *found = NCLRFindGameView(subview);
        if (found) return found;
    }
    return nil;
}

/// The window the game draws into, when it is on screen.
static UIWindow *NCLRGameWindow(void) {
    UIWindow *fallback = nil;
    UIWindow *key = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *candidate in ((UIWindowScene *)scene).windows) {
            if (candidate.hidden || candidate.alpha < 0.01) continue;
            // winit's view can sit inside a container: search the subtree,
            // not only the controller's root view.
            if (NCLRFindGameView(candidate)) return candidate;
            if (candidate.isKeyWindow) key = candidate;
            else if (!fallback) fallback = candidate;
        }
    }
    // No view class matched (a different winit build): the key window is
    // where the game draws, the launcher's is only the last resort.
    return key ?: fallback ?: UIApplication.sharedApplication.keyWindow;
}

/// iOS 17/18 can leave the game's freshly created window unkeyed (the
/// launcher's window was key a moment earlier), and a view in a non-key window
/// still draws but can miss the first finger. Make the game window key and
/// keep the winit view interactive; the touch layer itself lives in the
/// engine, this only removes the shell-side reasons a tap would not arrive.
static void NCLREnsureGameViewInteractive(void) {
    UIWindow *window = NCLRGameWindow();
    if (!window) return;
    UIView *game = NCLRFindGameView(window);
    if (!game) return;
    if (!game.userInteractionEnabled) game.userInteractionEnabled = YES;
    if (!game.multipleTouchEnabled) game.multipleTouchEnabled = YES;
    BOOL anyKey = NO;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *candidate in ((UIWindowScene *)scene).windows) {
            if (candidate.hidden || candidate.alpha < 0.01) continue;
            if (candidate.isKeyWindow) {
                anyKey = YES;
                break;
            }
        }
        if (anyKey) break;
    }
    if (!anyKey && !window.isKeyWindow) {
        [window makeKeyWindow];
        NCLRLog(@"window: made the game window key for touch");
    }
    static BOOL logged;
    if (!logged) {
        logged = YES;
        NCLRLog(@"window: game view %@ interactive=%d multi=%d key=%d",
                NSStringFromClass(game.class), game.userInteractionEnabled,
                game.multipleTouchEnabled, window.isKeyWindow);
    }
}

/// Quit Game ends the engine, not the app: drop the game windows so the
/// launcher window underneath is the one the player sees again.
static void NCLRHideGameWindows(void) {
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (NCLRIsGameView(window.rootViewController.view)) {
                window.hidden = YES;
            }
        }
    }
}

- (UIWindow *)keyWindowForPointer {
    UIWindow *game = NCLRGameWindow();
    if (game) return game;
    UIWindow *fallback = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *candidate in ((UIWindowScene *)scene).windows) {
            if (candidate.hidden || candidate.alpha < 0.01) continue;
            if (candidate.isKeyWindow) return candidate;
            if (!fallback) fallback = candidate;
        }
    }
    return fallback;
}

/// The view the game actually draws into: winit's view controller owns it, and
/// it can be inset or rotated inside the window. Attaching the pointer
/// interaction to the window instead put every reported location off by that
/// inset, which is the fixed gap between the system pointer and the game's own
/// cursor.
- (UIView *)pointerTargetView {
    UIWindow *window = [self keyWindowForPointer];
    UIView *view = window.rootViewController.view;
    static BOOL logged;
    if (!logged && view) {
        logged = YES;
        NCLRLog(@"pointer: target %@ %.0fx%.0f scale %.1f",
                NSStringFromClass(view.class), view.bounds.size.width,
                view.bounds.size.height, view.contentScaleFactor);
    }
    return view ?: window;
}

- (void)pointerLockStateChanged:(NSNotification *)note {
    (void)note;
    // The system drops the lock by itself (its own release gesture, a scene
    // that stops qualifying). Re-derive what we hide and heal any button the
    // path change swallowed; the next click asks for the lock again.
    [self updateLockState];
}

- (void)windowBecameKey:(NSNotification *)note {
    (void)note;
    // The game window is up: this is the earliest safe point to put the
    // virtual-mouse pad on its winit view and the touch bridge on the window.
    [self ensureTouchBridge];
    [NCLRVirtualMouse.shared attach];
    if (self.lockDesired) {
        [self requestPointerLock];
    }
    // The window may have been missing when start() first attached the pointer
    // gesture; make sure it is on the view before the state is read.
    [self ensureHoverForView:[self pointerTargetView]];
    [self updateLockState];
}

- (void)buttonWatchTick:(NSTimer *)timer {
    (void)timer;
    [self reconcileButtons];
}

- (void)updateLockState {
    BOOL locked = NO;
    if (@available(iOS 14.1, *)) {
        for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
            if (![scene isKindOfClass:UIWindowScene.class]) continue;
            if (((UIWindowScene *)scene).pointerLockState.isLocked) {
                locked = YES;
                break;
            }
        }
    }
    if (locked == self.lockHeld) return;
    self.lockHeld = locked;
    [self syncSystemPointerHidden];
    // A lock transition is the one moment a button's release can go missing:
    // the press came down on one pointer path and the release leaves on the
    // other. Release everything so no mining/use latch can survive it.
    [self releaseAllButtons];
}

- (void)refreshPointerLock {
    // The engine holds the pointer while the game runs: it draws the cursor in
    // menus, so there is no second system pointer to line up with it. That
    // works on iPadOS, which grants the lock; on iPhone the lock path leaves no
    // cursor at all (the reported missing dot), so the phone keeps the system
    // pointer and only the game's deltas turn the view.
    BOOL desired = NCLRPointerLockAvailable() && NCLRPointerLockWanted &&
                   horizon_ios_pointer_hidden() != 0;
    if (desired != self.lockDesired) {
        self.lockDesired = desired;
        NCLRLog(@"pointer: lock desired=%d", desired);
        // A menu opens with the lock still held: hide state has to follow the
        // new intent before UIKit answers, or the arrow stays hidden.
        [self syncSystemPointerHidden];
        [self requestPointerLock];
    }
    [self updateLockState];
}

- (void)requestPointerLock {
    UIWindow *window = [self keyWindowForPointer];
    // Ask the window's own root controller, not a presented alert: the
    // preference that matters is the one the game's window reads.
    UIViewController *controller = window.rootViewController;
    if ([controller respondsToSelector:@selector(setNeedsUpdateOfPrefersPointerLocked)]) {
        [controller setNeedsUpdateOfPrefersPointerLocked];
    }
}

- (void)reconcileButtons {
    GCMouse *mouse = self.mouse;
    if (!mouse) {
        [self setButton:0 down:NO];
        [self setButton:1 down:NO];
        [self setButton:2 down:NO];
        self.leftLockout = NO;
        self.rightLockout = NO;
        self.middleLockout = NO;
        return;
    }
    [self reconcileButton:0 pressed:mouse.mouseInput.leftButton.isPressed
                  lockout:&_leftLockout];
    [self reconcileButton:1 pressed:mouse.mouseInput.rightButton.isPressed
                  lockout:&_rightLockout];
    [self reconcileButton:2 pressed:mouse.mouseInput.middleButton.isPressed
                  lockout:&_middleLockout];
}

/// One button's polled state. A lockout means the pointer path changed mid-press
/// (granting or dropping the lock): we already told the game it came up, so the
/// physical button stays out of the game until the finger/mouse really does
/// let go, instead of silently pressing it again and wedging a mining latch.
- (void)reconcileButton:(int)button pressed:(BOOL)pressed lockout:(BOOL *)lockout {
    if (*lockout) {
        if (pressed) return;
        *lockout = NO;
    }
    [self setButton:button down:pressed];
}

/// The pointer path is about to change: release every button now, and keep the
/// physically-held ones suppressed until they are released for real.
- (void)releaseAllButtons {
    GCMouse *mouse = self.mouse;
    if (mouse) {
        self.leftLockout = mouse.mouseInput.leftButton.isPressed;
        self.rightLockout = mouse.mouseInput.rightButton.isPressed;
        self.middleLockout = mouse.mouseInput.middleButton.isPressed;
    }
    [self setButton:0 down:NO];
    [self setButton:1 down:NO];
    [self setButton:2 down:NO];
}

- (void)setButton:(int)button down:(BOOL)down {
    BOOL *slot = NULL;
    switch (button) {
        case 0: slot = &_leftDown; break;
        case 1: slot = &_rightDown; break;
        case 2: slot = &_middleDown; break;
        default: return;
    }
    if (*slot == down) return;
    *slot = down;
    horizon_ios_hardware_mouse_button(button, down ? 1 : 0);
    if (!down && self.lockDesired && !self.lockHeld) {
        // A click is the user gesture iPadOS wants before it grants back a lock
        // it dropped, and the field rule is to ask on the release: asking on
        // the press flips the pointer path in the middle of the click and
        // strands its release on the other one.
        [self requestPointerLock];
    }
}

- (void)syncSystemPointerHidden {
    UIView *view = [self pointerTargetView];
    // The game draws its own cursor dot in every screen now, so the system
    // arrow is hidden whenever a real mouse is attached while the game runs:
    // two pointers can only disagree about where a click lands. Without a
    // mouse (touch, controller) there is no arrow to hide.
    NCLRSystemPointerHidden = NCLRPointerLockWanted && (self.lockHeld || self.realMouse);
    [self ensureHoverForView:view];
    if (self.pointerHiding && self.pointerHidingView == view) {
        if (NCLRSystemPointerHidden != self.pointerHidden) {
            self.pointerHidden = NCLRSystemPointerHidden;
            [self.pointerHiding invalidate];
        }
        return;
    }
    if (self.pointerHiding) {
        [self.pointerHidingView removeInteraction:self.pointerHiding];
        self.pointerHiding = nil;
        self.pointerHidingView = nil;
    }
    if (!view) return;
    static NCLRHiddenPointerDelegate *hiddenPointer;
    if (!hiddenPointer) hiddenPointer = [NCLRHiddenPointerDelegate new];
    self.pointerHiding = [[UIPointerInteraction alloc] initWithDelegate:hiddenPointer];
    self.pointerHidingView = view;
    self.pointerHidden = NCLRSystemPointerHidden;
    [view addInteraction:self.pointerHiding];
}

/// The hover recognizer is attached once per view and survives the pointer
/// interaction being re-created for a lock change.
- (void)ensureHoverForView:(UIView *)view {
    if (!view) return;
    if (self.pointerHover && self.pointerHover.view == view) return;
    if (self.pointerHover) {
        [self.pointerHover.view removeGestureRecognizer:self.pointerHover];
        self.pointerHover = nil;
    }
    static NCLRHiddenPointerDelegate *hoverTarget;
    if (!hoverTarget) hoverTarget = [NCLRHiddenPointerDelegate new];
    UIHoverGestureRecognizer *hover =
        [[UIHoverGestureRecognizer alloc] initWithTarget:hoverTarget action:@selector(hovered:)];
    hover.cancelsTouchesInView = NO;
    [view addGestureRecognizer:hover];
    self.pointerHover = hover;
}

- (uint8_t)modifiersForInput:(GCKeyboardInput *)input {
    GCControllerButtonInput *leftShift = [input buttonForKeyCode:GCKeyCodeLeftShift];
    GCControllerButtonInput *rightShift = [input buttonForKeyCode:GCKeyCodeRightShift];
    GCControllerButtonInput *leftControl = [input buttonForKeyCode:GCKeyCodeLeftControl];
    GCControllerButtonInput *rightControl = [input buttonForKeyCode:GCKeyCodeRightControl];
    GCControllerButtonInput *leftAlt = [input buttonForKeyCode:GCKeyCodeLeftAlt];
    GCControllerButtonInput *rightAlt = [input buttonForKeyCode:GCKeyCodeRightAlt];
    GCControllerButtonInput *leftCommand = [input buttonForKeyCode:GCKeyCodeLeftGUI];
    GCControllerButtonInput *rightCommand = [input buttonForKeyCode:GCKeyCodeRightGUI];
    BOOL shift = leftShift.isPressed || rightShift.isPressed;
    BOOL control = leftControl.isPressed || rightControl.isPressed;
    BOOL alternate = leftAlt.isPressed || rightAlt.isPressed;
    BOOL command = leftCommand.isPressed || rightCommand.isPressed;
    return (shift ? 1 : 0) | (control ? 2 : 0) | (alternate ? 4 : 0) |
           (command ? 8 : 0) | (self.capsLock ? 16 : 0);
}

- (void)attachKeyboard:(GCKeyboard *)keyboard {
    if (!keyboard) return;
    __weak typeof(self) weakSelf = self;
    keyboard.keyboardInput.keyChangedHandler =
        ^(GCKeyboardInput *input, GCControllerButtonInput *key, GCKeyCode keyCode, BOOL pressed) {
        (void)key;
        NCLRRunOnMain(^{
            NCLRHardwareInput *strongSelf = weakSelf;
            if (!strongSelf) return;
            if (keyCode == GCKeyCodeCapsLock && pressed) {
                strongSelf.capsLock = !strongSelf.capsLock;
            }
            uint8_t modifiers = [strongSelf modifiersForInput:input];
            NSNumber *code = @(keyCode);
            BOOL repeat = pressed && [strongSelf.keysDown containsObject:code];
            if (pressed) {
                [strongSelf.keysDown addObject:code];
            } else {
                [strongSelf.keysDown removeObject:code];
            }
            if (keyCode >= 0x3A && keyCode <= 0x45) {
                NCLRLog(@"hardware function key usage=%d pressed=%d", (int)keyCode, pressed ? 1 : 0);
            }
            horizon_ios_hardware_key((uint16_t)keyCode, pressed ? 1 : 0, repeat ? 1 : 0, modifiers);
        });
    };
}

- (void)detachKeyboard:(BOOL)releaseKeys {
    GCKeyboard *keyboard = self.keyboard;
    if (keyboard) {
        keyboard.keyboardInput.keyChangedHandler = nil;
    }
    self.keyboard = nil;
    if (releaseKeys) {
        for (NSNumber *code in self.keysDown) {
            horizon_ios_hardware_key((uint16_t)code.unsignedIntegerValue, 0, 0, 0);
        }
    }
    [self.keysDown removeAllObjects];
    self.capsLock = NO;
}

/// A real mouse report is the only proof that a `GCMouse.current` is not a
/// placeholder (see `refreshDevices`).
- (void)noteMouseActivity {
    self.lastMouseActivity = CFAbsoluteTimeGetCurrent();
    self.sawMouseEvent = YES;
}

- (void)attachMouse:(GCMouse *)mouse {
    if (!mouse) return;
    mouse.handlerQueue = dispatch_get_main_queue();
    mouse.mouseInput.mouseMovedHandler = ^(GCMouseInput *input, float deltaX, float deltaY) {
        (void)input;
        // GameController calls this on the main queue at the mouse's report
        // rate. Passing each report straight on lets the game's own accumulator
        // feed one turn per frame; batching here added a queue hop and made the
        // view move in steps.
        NCLRHardwareInput *hardware = NCLRHardwareInput.shared;
        [hardware noteMouseActivity];
        [hardware applyMotionDX:deltaX dy:deltaY];
    };
    mouse.mouseInput.leftButton.pressedChangedHandler =
        ^(GCControllerButtonInput *button, float value, BOOL pressed) {
        (void)button; (void)value;
        NCLRRunOnMain(^{
            [NCLRHardwareInput.shared noteMouseActivity];
            [NCLRHardwareInput.shared setButton:0 down:pressed];
        });
    };
    mouse.mouseInput.rightButton.pressedChangedHandler =
        ^(GCControllerButtonInput *button, float value, BOOL pressed) {
        (void)button; (void)value;
        NCLRRunOnMain(^{
            [NCLRHardwareInput.shared noteMouseActivity];
            [NCLRHardwareInput.shared setButton:1 down:pressed];
        });
    };
    mouse.mouseInput.middleButton.pressedChangedHandler =
        ^(GCControllerButtonInput *button, float value, BOOL pressed) {
        (void)button; (void)value;
        NCLRRunOnMain(^{
            [NCLRHardwareInput.shared noteMouseActivity];
            [NCLRHardwareInput.shared setButton:2 down:pressed];
        });
    };
    // The scroll wheel arrives as raw axes: vertical motion rides the first
    // axis with the sign flipped, horizontal motion the second. The game reads
    // a positive delta as a scroll up, so negate the vertical axis here.
    mouse.mouseInput.scroll.valueChangedHandler =
        ^(GCControllerDirectionPad *pad, float xValue, float yValue) {
        (void)pad;
        float horizontal = yValue;
        float vertical = -xValue;
        if (horizontal == 0.0f && vertical == 0.0f) return;
        NCLRRunOnMain(^{
            [NCLRHardwareInput.shared noteMouseActivity];
            horizon_ios_hardware_mouse_scroll(horizontal, vertical);
        });
    };
    self.cursorReady = NO;
    self.hasAbsolutePixel = NO;
    self.lastAbsolutePixel = CGPointMake(-1.0, -1.0);
    [self reconcileButtons];
    [self applyMotionDX:0.0f dy:0.0f];
}

- (void)detachMouse {
    GCMouse *mouse = self.mouse;
    if (mouse) {
        mouse.mouseInput.mouseMovedHandler = nil;
        mouse.mouseInput.leftButton.pressedChangedHandler = nil;
        mouse.mouseInput.rightButton.pressedChangedHandler = nil;
        mouse.mouseInput.middleButton.pressedChangedHandler = nil;
        mouse.mouseInput.scroll.valueChangedHandler = nil;
    }
    os_unfair_lock_lock(&NCLRMotionLock);
    NCLRMotionDX = 0.0f;
    NCLRMotionDY = 0.0f;
    NCLRMotionFlushScheduled = false;
    os_unfair_lock_unlock(&NCLRMotionLock);
    self.mouse = nil;
    for (int button = 0; button < 3; button++) {
        [self setButton:button down:NO];
    }
    self.leftLockout = NO;
    self.rightLockout = NO;
    self.middleLockout = NO;
    self.cursorReady = NO;
    self.hasAbsolutePixel = NO;
    self.lastAbsolutePixel = CGPointMake(-1.0, -1.0);
}

- (void)applyMotionDX:(float)deltaX dy:(float)deltaY {
    // Hover reports can be missed when the view appeared after start(); attach
    // on the first mouse report as well.
    [self ensureHoverForView:[self pointerTargetView]];
    UIWindow *window = NCLRGameWindow();
    if (!window) {
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *candidate in ((UIWindowScene *)scene).windows) {
            if (candidate.isKeyWindow && !candidate.hidden) {
                window = candidate;
                break;
            }
        }
        if (window) break;
    }
    }
    if (!window) {
        for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
            if (![scene isKindOfClass:UIWindowScene.class]) continue;
            for (UIWindow *candidate in ((UIWindowScene *)scene).windows) {
                if (!candidate.hidden && candidate.alpha > 0.01) {
                    window = candidate;
                    break;
                }
            }
            if (window) break;
        }
    }
    UIScreen *screen = window.screen ?: UIScreen.mainScreen;
    CGSize size = window ? window.bounds.size : screen.bounds.size;
    if (size.width < 1.0 || size.height < 1.0) return;
    // The engine's hidden flag flips when a screen opens or a world starts.
    // Ask UIKit for the new lock the moment it changes; asking once per motion
    // sample made the lock re-evaluate at the mouse's report rate.
    if ((horizon_ios_pointer_hidden() != 0) != self.lockDesired) {
        [self refreshPointerLock];
    }
    UIView *surface = window.rootViewController.view;
    CGFloat scale = (surface && surface.contentScaleFactor > 0.0)
        ? surface.contentScaleFactor
        : (screen.scale > 0.0 ? screen.scale : 1.0);
    if (!self.cursorReady || !CGSizeEqualToSize(self.cursorBounds, size)) {
        self.cursor = CGPointMake(size.width * 0.5, size.height * 0.5);
        self.cursorBounds = size;
        self.cursorReady = YES;
    }
    CGFloat x = fmax(0.0, fmin(size.width - 1.0, self.cursor.x + deltaX));
    CGFloat y = fmax(0.0, fmin(size.height - 1.0, self.cursor.y + deltaY));
    self.cursor = CGPointMake(x, y);
    float dx = NCLRMouseSwapAxes ? deltaY : deltaX;
    float dy = NCLRMouseSwapAxes ? deltaX : deltaY;
    if (NCLRMouseInvertX) dx = -dx;
    if (NCLRMouseInvertY) dy = -dy;
    dx *= NCLRMouseSensitivity;
    dy *= NCLRMouseSensitivity;
    // In game only the delta matters; keep the last absolute position for the
    // clicks that land on a menu later, because GCMouse has no position of its
    // own and an unknown pointer must not pin the game cursor to (0, 0).
    if (self.lockDesired && self.lockHeld) {
        // Locked: the system pointer is hidden and the game draws its own, so
        // this accumulated position is the only cursor there is. It must move
        // with the motion; holding the last UIKit report froze it.
        CGPoint position = CGPointMake(x * scale, y * scale);
        if (size.height > 0.0) {
            position.y = size.height * scale - position.y;
        }
        horizon_ios_hardware_mouse_motion(dx, -dy, position.x, position.y);
        return;
    }
    // Not locked (iPhone never grants the lock, and iPadOS drops it in Split
    // View): UIKit's absolute reports are the pointer itself. GCMouse deltas
    // are a second, independent integration; when both ran the game's dot and
    // the system pointer disagreed and the two cursors jumped between
    // positions. With a real mouse the hover report is the only source.
    if (self.realMouse && !self.lockHeld) {
        return;
    }
    NSTimeInterval now = CFAbsoluteTimeGetCurrent();
    BOOL fresh = self.hasAbsolutePixel && now - self.lastAbsoluteTime < 0.3;
    if (fresh) {
        return;
    }
    // The synthetic position is in the same space as notePointerAtPixel's: Y
    // from the bottom of the window, which is what the game's iOS window takes.
    CGPoint absolute = CGPointMake(x * scale, y * scale);
    if (size.height > 0.0) {
        absolute.y = size.height * scale - absolute.y;
    }
    horizon_ios_hardware_mouse_motion(dx, -dy, absolute.x, absolute.y);
}

- (void)notePointerAtPixel:(CGPoint)pixel {
    if (!self.realMouse) {
        // The pointer is here: GCMouse may stay silent on some systems, and
        // the system arrow has to hide either way.
        self.realMouse = YES;
        [self syncSystemPointerHidden];
    }
    CGPoint previous = self.lastAbsolutePixel;
    BOOL hadPrevious = self.hasAbsolutePixel;
    self.lastAbsolutePixel = pixel;
    self.hasAbsolutePixel = YES;
    self.lastAbsoluteTime = CFAbsoluteTimeGetCurrent();
    NCLRPointerPixel = pixel;
    // UIKit reports Y from the top, while the game's window on iOS takes the
    // pointer position with Y from the bottom: passing the raw value mirrored
    // the menu cursor vertically and the further the mouse moved the further
    // the two drifted apart. Send Y in the game's own space and keep the raw Y
    // for the movement that turns the camera.
    UIView *target = [self pointerTargetView];
    CGFloat targetScale = target.contentScaleFactor > 0.0 ? target.contentScaleFactor : 1.0;
    CGPoint absolute = pixel;
    if (target.bounds.size.height > 0.0) {
        absolute.y = target.bounds.size.height * targetScale - pixel.y;
    }
    static int logged;
    if (logged < 3) {
        logged++;
        NCLRLog(@"pointer: raw=(%.0f,%.0f) sent=(%.0f,%.0f) h=%.0f",
                pixel.x, pixel.y, absolute.x, absolute.y,
                target.bounds.size.height * targetScale);
    }
    if (!self.lockDesired) {
        // No pointer lock: the absolute position moves menus, and the movement
        // itself turns the camera while playing. Without this a menu cursor
        // sits still and the camera only moves from GCMouse's locked deltas.
        CGFloat dx = pixel.x - previous.x;
        CGFloat dy = pixel.y - previous.y;
        BOOL moved = hadPrevious && (dx != 0.0 || dy != 0.0);
        horizon_ios_hardware_mouse_motion(moved ? dx : 0.0, moved ? -dy : 0.0,
                                          absolute.x, absolute.y);
        return;
    }
    if (self.lockHeld || !hadPrevious) {
        // Locked: GCMouse is the motion source. Keep the position current so a
        // click that opens a menu lands under the pointer.
        horizon_ios_hardware_mouse_motion(0.0, 0.0, absolute.x, absolute.y);
        return;
    }
    // Playing without the lock (iPadOS refuses it in Stage Manager or Split
    // View, and drops it on its own gesture): GCMouse reports no deltas, so
    // turn the view from the pointer's own movement instead of leaving the
    // camera dead until a click wins the lock back.
    CGFloat dx = pixel.x - previous.x;
    CGFloat dy = pixel.y - previous.y;
    if (dx == 0.0 && dy == 0.0) return;
    horizon_ios_hardware_mouse_motion(dx, -dy, absolute.x, absolute.y);
}
@end

static void NCLRNotePointerAtPixel(CGPoint pixel) {
    [NCLRHardwareInput.shared notePointerAtPixel:pixel];
}

/// Writes the virtual-mouse state to both places a device can hand over: the
/// startup breadcrumbs (NCLRLog) and the engine's stderr, which is redirected
/// to Documents/engine.log while the game runs.


static NSString *NCLRModSwitchesPath(void) {
    return [NCLRDocuments() stringByAppendingPathComponent:@"horizon-mods.txt"];
}

#pragma mark - WASM memory

static NSString *const kNCLRWasmMemoryMibKey = @"NCLRWasmMemoryMib";
static NSInteger const kNCLRWasmMemoryDefaultMib = 1024;
static NSInteger const kNCLRWasmMemoryStepMib = 256;
static NSInteger const kNCLRWasmMemoryMinimumMib = 256;
static NSInteger const kNCLRWasmMemoryMaximumMib = 4096;

/// The wasm memory limit this device runs with, in MiB. The engine reserves a group's linear
/// memory up to this limit, so a lower value leaves the iOS process more address space.
static NSInteger NCLRWasmMemoryMib(void) {
    NSInteger value = [[NSUserDefaults standardUserDefaults] integerForKey:kNCLRWasmMemoryMibKey];
    if (value < kNCLRWasmMemoryMinimumMib || value > kNCLRWasmMemoryMaximumMib) {
        return kNCLRWasmMemoryDefaultMib;
    }
    return value / kNCLRWasmMemoryStepMib * kNCLRWasmMemoryStepMib;
}

/// Writes `wasm.memory_cap_mib` into horizon-mods.txt, the engine's own mod list. The line is
/// kept beside the mod switches and key bindings the launcher and the game store there.
static void NCLRWriteWasmMemoryCap(NSInteger mib) {
    NSString *path = NCLRModSwitchesPath();
    NSString *text = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil] ?: @"";
    NSMutableArray<NSString *> *lines = [NSMutableArray array];
    for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
        if (line.length == 0 || [line hasPrefix:@"wasm.memory_cap_mib:"]) continue;
        [lines addObject:line];
    }
    [lines addObject:[NSString stringWithFormat:@"wasm.memory_cap_mib:%ld", (long)mib]];
    [[lines componentsJoinedByString:@"\n"] writeToFile:path atomically:YES
        encoding:NSUTF8StringEncoding error:nil];
}

static NSDictionary<NSString *, NSNumber *> *NCLRReadModSwitches(void) {
    NSString *text = [NSString stringWithContentsOfFile:NCLRModSwitchesPath()
                                               encoding:NSUTF8StringEncoding error:nil];
    NSMutableDictionary *switches = [NSMutableDictionary dictionary];
    for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
        if (![line hasPrefix:@"mod."]) continue;
        NSRange colon = [line rangeOfString:@":"];
        if (colon.location == NSNotFound) continue;
        NSString *key = [line substringWithRange:NSMakeRange(3, colon.location - 3)];
        NSString *value = [[line substringFromIndex:colon.location + 1]
            stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
        switches[key] = @([value isEqualToString:@"true"]);
    }
    return switches;
}

static void NCLRWriteModSwitch(NSString *identifier, BOOL enabled, BOOL remove) {
    if (identifier.length == 0) return;
    NSString *path = NCLRModSwitchesPath();
    NSString *text = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil] ?: @"";
    NSMutableArray<NSString *> *lines = [NSMutableArray array];
    NSString *prefix = [NSString stringWithFormat:@"mod.%@:", identifier];
    for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
        if (line.length == 0 || [line hasPrefix:prefix]) continue;
        [lines addObject:line];
    }
    if (!remove) [lines addObject:[NSString stringWithFormat:@"mod.%@:%@", identifier, enabled ? @"true" : @"false"]];
    [[lines componentsJoinedByString:@"\n"] writeToFile:path atomically:YES
        encoding:NSUTF8StringEncoding error:nil];
}

@interface NCLRMod : NSObject
@property (nonatomic, copy) NSString *name;
@property (nonatomic, copy) NSString *path;
@property (nonatomic, assign) unsigned long long size;
@property (nonatomic, assign) BOOL enabled;
@property (nonatomic, copy) NSString *identifier;
@end

@implementation NCLRMod
@end

#pragma mark - Keymap

static NSString *const NCLRTouchControllerPreference = @"NCLRTouchController";
static NSString *const NCLRHardwareInputPreference = @"NCLRHardwareInputPreferences";

static NSString *NCLRKeypadPath(void) {
    return [NCLRDocuments() stringByAppendingPathComponent:@"keymap.json"];
}

static NSDictionary *NCLRKeypadConfiguration(NSData *data) {
    if (data.length == 0) return nil;
    id parsed = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if (![parsed isKindOfClass:NSDictionary.class]) return nil;
    NSDictionary *json = parsed;
    if (json[@"version"] && json[@"layouts"]) return nil;
    if (![json[@"layout"] isKindOfClass:NSDictionary.class] &&
        ![json[@"bindings"] isKindOfClass:NSDictionary.class] &&
        ![json[@"touchMode"] isKindOfClass:NSString.class] &&
        ![json[@"buttonSize"] isKindOfClass:NSNumber.class]) return nil;
    return json;
}

static NSDictionary *NCLRReadKeypadConfiguration(void) {
    return NCLRKeypadConfiguration([NSData dataWithContentsOfFile:NCLRKeypadPath()]);
}

static BOOL NCLRInputFlag(NSDictionary *json, NSString *key) {
    NSNumber *value = json[key];
    return [value isKindOfClass:NSNumber.class] && value.boolValue;
}

static CGFloat NCLRInputSensitivity(NSDictionary *json, NSString *key, CGFloat fallback,
                                    CGFloat minimum, CGFloat maximum) {
    NSNumber *value = json[key];
    if (![value isKindOfClass:NSNumber.class] || !isfinite(value.doubleValue)) return fallback;
    return MAX(minimum, MIN(maximum, value.doubleValue));
}

static NSString *NCLRTouchpadPath(void) {
    return [NCLRDocuments() stringByAppendingPathComponent:@"touchpad.json"];
}

static NCLRTouchpadProfile *NCLRReadTouchpadProfile(void) {
    NCLRTouchpadProfile *profile = [[NCLRTouchpadProfile alloc] initWithDocumentsDirectory:NCLRDocuments()];
    if (![NSFileManager.defaultManager fileExistsAtPath:NCLRTouchpadPath()]) {
        NSDictionary *legacy = NCLRReadKeypadConfiguration();
        if (NCLRInputFlag(legacy, @"experimentalPixelTouch")) {
            profile.movement = [legacy[@"bedrockMovement"] isEqual:@"joystick"] ? @"joystick" : @"dpad";
            profile.interaction = [legacy[@"bedrockInteraction"] isEqual:@"crosshair"] ? @"crosshair" : @"touch";
        }
    }
    return profile;
}

static NSString *NCLRActiveTouchController(void) {
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    NSString *selected = [defaults stringForKey:NCLRTouchControllerPreference];
    if ([selected isEqualToString:@"touchpad"] || [selected isEqualToString:@"keypad"]) return selected;

    NSDictionary *legacy = NCLRReadKeypadConfiguration();
    BOOL experimental = NCLRInputFlag(legacy, @"experimentalPixelTouch");
    selected = legacy && !experimental ? @"keypad" : @"touchpad";
    if (experimental && ![NSFileManager.defaultManager fileExistsAtPath:NCLRTouchpadPath()]) {
        NSError *error = nil;
        NCLRTouchpadProfile *profile = NCLRReadTouchpadProfile();
        if (![profile saveWithError:&error]) {
            NSLog(@"Unable to migrate touch controls: %@", error);
            return selected;
        }
    }
    [defaults setObject:selected forKey:NCLRTouchControllerPreference];
    return selected;
}

@interface NCLRInputPreferences : NSObject
@property (nonatomic, assign) BOOL gyroEnabled;
@property (nonatomic, assign) CGFloat gyroSensitivity;
@property (nonatomic, assign) BOOL gyroInvertX;
@property (nonatomic, assign) BOOL gyroInvertY;
@property (nonatomic, assign) BOOL mouseInvertX;
@property (nonatomic, assign) BOOL mouseInvertY;
@property (nonatomic, assign) BOOL mouseSwapAxes;
@property (nonatomic, assign) CGFloat mouseSensitivity;
+ (instancetype)shared;
- (void)save;
@end

@implementation NCLRInputPreferences
+ (instancetype)shared {
    static NCLRInputPreferences *preferences;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        preferences = [[NCLRInputPreferences alloc] init];
        NSDictionary *stored = [NSUserDefaults.standardUserDefaults dictionaryForKey:NCLRHardwareInputPreference];
        NSDictionary *json = stored ?: NCLRReadKeypadConfiguration();
        preferences.gyroEnabled = NCLRInputFlag(json, @"gyroEnabled");
        preferences.gyroInvertX = NCLRInputFlag(json, @"gyroInvertX");
        preferences.gyroInvertY = NCLRInputFlag(json, @"gyroInvertY");
        preferences.gyroSensitivity = NCLRInputSensitivity(json, @"gyroSensitivity", 1.0, 0.25, 2.5);
        preferences.mouseInvertX = NCLRInputFlag(json, @"mouseInvertX");
        preferences.mouseInvertY = NCLRInputFlag(json, @"mouseInvertY");
        preferences.mouseSwapAxes = NCLRInputFlag(json, @"mouseSwapAxes");
        // The editor's slider goes to 10x; a 5.0 ceiling loaded a saved 10x
        // back as 5x, so the virtual-mouse drag lost half its speed.
        preferences.mouseSensitivity = NCLRInputSensitivity(json, @"mouseSensitivity", 1.5, 0.5, 10.0);
        [preferences updateMouseMirrors];
        if (!stored) [preferences save];
    });
    return preferences;
}

- (void)updateMouseMirrors {
    NCLRMouseInvertX = self.mouseInvertX;
    NCLRMouseInvertY = self.mouseInvertY;
    NCLRMouseSwapAxes = self.mouseSwapAxes;
    NCLRMouseSensitivity = self.mouseSensitivity;
}

- (void)save {
    [self updateMouseMirrors];
    [NSUserDefaults.standardUserDefaults setObject:@{
        @"gyroEnabled": @(self.gyroEnabled),
        @"gyroSensitivity": @(self.gyroSensitivity),
        @"gyroInvertX": @(self.gyroInvertX),
        @"gyroInvertY": @(self.gyroInvertY),
        @"mouseInvertX": @(self.mouseInvertX),
        @"mouseInvertY": @(self.mouseInvertY),
        @"mouseSwapAxes": @(self.mouseSwapAxes),
        @"mouseSensitivity": @(self.mouseSensitivity),
    } forKey:NCLRHardwareInputPreference];
}
@end

static NSString *const NCLRInventoryEscape = @"inventoryEscape";
static NSString *const NCLRPauseEscape = @"pauseEscape";
static NSString *const NCLRInventoryKeyboard = @"inventoryKeyboard";
static NSString *const NCLRPauseKeyboard = @"pauseKeyboard";

static BOOL NCLRIsMenuKey(NSString *key) {
    return [key isEqualToString:NCLRInventoryEscape] || [key isEqualToString:NCLRPauseEscape] ||
        [key isEqualToString:NCLRInventoryKeyboard] || [key isEqualToString:NCLRPauseKeyboard];
}

static CGFloat NCLRKeyWidthForPosition(NSDictionary *position, NSString *key) {
    CGFloat height = [position[@"size"] doubleValue];
    CGFloat width = [position[@"width"] doubleValue];
    if (!isfinite(width) || width <= 0.0) {
        width = NCLRIsMenuKey(key) ? height * 2.2 : height;
    }
    return MAX(0.045, MIN(1.0, width));
}

@interface NCLRKeymap : NSObject
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSString *> *bindings;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSDictionary *> *positions;
@property (nonatomic, strong) NSMutableSet<NSString *> *deletedKeys;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSString *> *triggerModes;
@property (nonatomic, strong) NSMutableSet<NSString *> *swipeThroughKeys;
@property (nonatomic, assign) CGFloat buttonSize;
@property (nonatomic, assign) CGFloat opacity;
@property (nonatomic, copy) NSString *touchMode;
@property (nonatomic, assign) BOOL splitControls;
@property (nonatomic, assign) BOOL dynamicJoystick;
/// Drag mode: the shell draws no touch controls and the game takes the pointer
/// from a draggable pad with left/right buttons instead of taps.
@property (nonatomic, assign) BOOL virtualMouse;
@property (nonatomic, assign) NSInteger layoutVersion;
@property (nonatomic, assign) BOOL leftHanded;
@property (nonatomic, assign) BOOL joystickSprint;
@property (nonatomic, assign) CGFloat sensitivity;
@property (nonatomic, assign) CGFloat joystickDeadzone;
@property (nonatomic, assign) BOOL sprintButton;
@property (nonatomic, assign) NSInteger buttonStyle;
@property (nonatomic, assign) BOOL iconLabels;
@property (nonatomic, strong) NSMutableSet<NSString *> *hiddenKeys;
@property (nonatomic, strong) NSMutableArray<NSMutableDictionary *> *menuKeys;
+ (instancetype)shared;
- (BOOL)isHidden:(NSString *)key;
- (void)setHidden:(BOOL)hidden forKey:(NSString *)key;
- (void)applyPreset:(NSString *)preset;
- (void)load;
- (void)save;
- (BOOL)saveWithError:(NSError **)error;
- (NSString *)path;
- (void)addKey:(NSString *)key label:(NSString *)label;
- (NSString *)addMenuKey:(NSString *)key label:(NSString *)label screen:(NSInteger)screen;
- (NSString *)labelForCanvasKey:(NSString *)key;
- (BOOL)isMenuCanvasKey:(NSString *)key;
/// Whether a touch at `point` (points) lands on a control the game draws for
/// the current layout. Used to keep the virtual-mouse drag from also turning
/// the view when the finger starts on the joystick or a button.
- (BOOL)touchesControlAtPoint:(CGPoint)point inSize:(CGSize)size;
- (void)resetLayout;
@end

@implementation NCLRKeymap
+ (instancetype)shared {
    static NCLRKeymap *keymap;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        keymap = [[NCLRKeymap alloc] init];
        [keymap load];
    });
    return keymap;
}

- (NSString *)path {
    return NCLRKeypadPath();
}

- (void)load {
    self.buttonSize = 1.0;
    self.bindings = [@{
        @"forward" : @"W",
        @"back" : @"S",
        @"left" : @"A",
        @"right" : @"D",
        @"jump" : @"Space",
        @"sneak" : @"Shift",
        @"sprint" : @"Ctrl",
        @"attack" : @"MouseLeft",
        @"use" : @"MouseRight",
        @"inventory" : @"E",
        @"chat" : @"T",
        @"pause" : @"Esc",
        @"settings" : @"F1",
        @"debug" : @"F3",
        @"perspective" : @"F5",
        @"offhand" : @"F",
        @"shield" : @"MouseRight",
        @"move" : @"移动",
        NCLRInventoryEscape : @"ESC",
        NCLRPauseEscape : @"ESC",
        NCLRInventoryKeyboard : @"键盘",
        NCLRPauseKeyboard : @"键盘",
    } mutableCopy];
    self.opacity = 0.55;
    self.layoutVersion = 2;
    self.deletedKeys = [NSMutableSet set];
    self.triggerModes = [NSMutableDictionary dictionary];
    self.swipeThroughKeys = [NSMutableSet set];
    self.menuKeys = [NSMutableArray array];
    self.leftHanded = NO;
    self.joystickSprint = NO;
    self.sensitivity = 1.0;
    self.joystickDeadzone = 0.16;
    self.sprintButton = YES;
    self.buttonStyle = 0;
    self.iconLabels = NO;
    self.hiddenKeys = [NSMutableSet setWithArray:@[@"settings", @"debug", @"perspective", @"offhand", @"shield"]];
    self.touchMode = @"crosshair";
    self.splitControls = NO;
    self.dynamicJoystick = NO;
    self.virtualMouse = NO;
    NCLRVirtualMouseMode = NO;
    self.positions = [@{
        NCLRInventoryEscape : @{@"x": @0.057, @"y": @0.066, @"size": @0.092},
        NCLRPauseEscape : @{@"x": @0.057, @"y": @0.066, @"size": @0.092},
        NCLRInventoryKeyboard : @{@"x": @0.18, @"y": @0.066, @"size": @0.092},
        NCLRPauseKeyboard : @{@"x": @0.18, @"y": @0.066, @"size": @0.092},
        @"forward" : @{ @"x" : @0.10, @"y" : @0.80, @"size" : @0.10 },
        @"back" : @{ @"x" : @0.16, @"y" : @0.88, @"size" : @0.08 },
        @"left" : @{ @"x" : @0.07, @"y" : @0.88, @"size" : @0.08 },
        @"right" : @{ @"x" : @0.20, @"y" : @0.74, @"size" : @0.08 },
        @"jump" : @{ @"x" : @0.86, @"y" : @0.78, @"size" : @0.15 },
        @"sneak" : @{ @"x" : @0.72, @"y" : @0.88, @"size" : @0.09 },
        @"sprint" : @{ @"x" : @0.30, @"y" : @0.90, @"size" : @0.07 },
        @"attack" : @{ @"x" : @0.93, @"y" : @0.62, @"size" : @0.13 },
        @"use" : @{ @"x" : @0.78, @"y" : @0.64, @"size" : @0.12 },
        @"inventory" : @{ @"x" : @0.76, @"y" : @0.12, @"size" : @0.065 },
        @"chat" : @{ @"x" : @0.84, @"y" : @0.12, @"size" : @0.065 },
        @"pause" : @{ @"x" : @0.92, @"y" : @0.12, @"size" : @0.065 },
        @"settings" : @{ @"x" : @0.68, @"y" : @0.12, @"size" : @0.060 },
        @"debug" : @{ @"x" : @0.60, @"y" : @0.12, @"size" : @0.055 },
        @"perspective" : @{ @"x" : @0.52, @"y" : @0.12, @"size" : @0.055 },
        @"offhand" : @{ @"x" : @0.44, @"y" : @0.12, @"size" : @0.060 },
        @"shield" : @{ @"x" : @0.36, @"y" : @0.12, @"size" : @0.060 },
        @"keyboard" : @{ @"x" : @0.66, @"y" : @0.12, @"size" : @0.065 },
        @"move" : @{ @"x" : @0.14, @"y" : @0.74, @"size" : @0.28 },
    } mutableCopy];
    NSDictionary *json = NCLRReadKeypadConfiguration();
    NSNumber *size = json[@"buttonSize"];
    if ([size isKindOfClass:[NSNumber class]]) {
        self.buttonSize = MAX(0.5, MIN(2.0, size.doubleValue));
    }
    NSNumber *opacity = json[@"opacity"];
    if ([opacity isKindOfClass:[NSNumber class]]) {
        self.opacity = MAX(0.15, MIN(1.0, opacity.doubleValue));
    }
    NSString *mode = NCLRString(json[@"touchMode"]);
    if (mode.length > 0) {
        self.touchMode = mode;
    }
    NSNumber *splitControls = json[@"splitControls"];
    if ([splitControls isKindOfClass:NSNumber.class]) self.splitControls = splitControls.boolValue;
    NSNumber *dynamic = json[@"dynamicJoystick"];
    if ([dynamic isKindOfClass:[NSNumber class]]) {
        self.dynamicJoystick = dynamic.boolValue;
    }
    NSNumber *virtualMouse = json[@"virtualMouse"];
    if ([virtualMouse isKindOfClass:[NSNumber class]]) {
        self.virtualMouse = virtualMouse.boolValue;
    }
    NCLRVirtualMouseMode = self.virtualMouse;
    NSNumber *left = json[@"leftHanded"];
    if ([left isKindOfClass:[NSNumber class]]) self.leftHanded = left.boolValue;
    NSNumber *joystickSprint = json[@"joystickSprint"];
    if ([joystickSprint isKindOfClass:[NSNumber class]]) self.joystickSprint = joystickSprint.boolValue;
    NSNumber *sensitivity = json[@"sensitivity"];
    if ([sensitivity isKindOfClass:[NSNumber class]]) {
        self.sensitivity = MAX(0.5, MIN(2.0, sensitivity.doubleValue));
    }
    if ([json[@"triggerModes"] isKindOfClass:NSDictionary.class]) {
        self.triggerModes = [json[@"triggerModes"] mutableCopy];
    }
    NSArray *swipeThrough = json[@"swipeThrough"];
    if ([swipeThrough isKindOfClass:NSArray.class]) {
        [self.swipeThroughKeys removeAllObjects];
        for (id key in swipeThrough) {
            if ([key isKindOfClass:NSString.class]) [self.swipeThroughKeys addObject:key];
        }
    }
    NSNumber *deadzone = json[@"joystickDeadzone"];
    if ([deadzone isKindOfClass:[NSNumber class]]) {
        self.joystickDeadzone = MAX(0.05, MIN(0.35, deadzone.doubleValue));
    }
    NSNumber *sprintButton = json[@"sprintButton"];
    if ([sprintButton isKindOfClass:[NSNumber class]]) {
        self.sprintButton = sprintButton.boolValue;
    }
    NSNumber *buttonStyle = json[@"buttonStyle"];
    if ([buttonStyle isKindOfClass:[NSNumber class]]) {
        self.buttonStyle = MAX(0, MIN(2, buttonStyle.integerValue));
    }
    NSNumber *iconLabels = json[@"iconLabels"];
    if ([iconLabels isKindOfClass:[NSNumber class]]) {
        self.iconLabels = iconLabels.boolValue;
    }
    NSDictionary *saved = json[@"bindings"];
    if ([saved isKindOfClass:[NSDictionary class]]) {
        for (NSString *key in saved) {
            NSString *value = NCLRString(saved[key]);
            if (key.length > 0 && value.length > 0) {
                self.bindings[key] = value;
            }
        }
    }
    NSDictionary *layout = json[@"layout"];
    if ([layout isKindOfClass:[NSDictionary class]]) {
        for (NSString *key in layout) {
            id value = layout[key];
            if (![value isKindOfClass:NSDictionary.class]) continue;
            NSNumber *x = value[@"x"], *y = value[@"y"], *size = value[@"size"], *width = value[@"width"];
            if (![x isKindOfClass:NSNumber.class] || ![y isKindOfClass:NSNumber.class] ||
                !isfinite(x.doubleValue) || !isfinite(y.doubleValue) ||
                x.doubleValue < 0 || x.doubleValue > 1 || y.doubleValue < 0 || y.doubleValue > 1) continue;
            if (![size isKindOfClass:NSNumber.class] || !isfinite(size.doubleValue)) {
                size = self.positions[key][@"size"] ?: @0.12;
            }
            CGFloat widthValue = [width isKindOfClass:NSNumber.class] && isfinite(width.doubleValue)
                ? width.doubleValue : (NCLRIsMenuKey(key) ? size.doubleValue * 2.2 : size.doubleValue);
            self.positions[key] = @{@"x": x, @"y": y,
                                    @"size": @(MAX(0.045, MIN(0.45, size.doubleValue))),
                                    @"width": @(MAX(0.045, MIN(1.0, widthValue)))};

        }
    }
    NSArray *menuKeys = json[@"menuKeys"];
    if ([menuKeys isKindOfClass:NSArray.class]) {
        [self.menuKeys removeAllObjects];
        for (id raw in menuKeys) {
            if (![raw isKindOfClass:NSDictionary.class]) continue;
            NSString *identifier = NCLRString(raw[@"id"]);
            NSString *screen = NCLRString(raw[@"screen"]);
            NSString *label = NCLRString(raw[@"label"]);
            BOOL validScreen = [screen isEqualToString:@"inventory"] || [screen isEqualToString:@"pause"];
            if (identifier.length == 0 || !validScreen ||
                ![label isKindOfClass:NSString.class] || label.length == 0) continue;
            [self.menuKeys addObject:[@{@"id": identifier, @"screen": screen, @"label": label} mutableCopy]];
            if (self.positions[identifier] == nil) {
                self.positions[identifier] = @{@"x": @0.5, @"y": @0.5,
                                               @"size": @0.12, @"width": @0.12};
            }
        }
    }
    NSArray *deleted = json[@"deletedKeys"];
    if ([deleted isKindOfClass:NSArray.class]) {
        for (id key in deleted) {
            if ([key isKindOfClass:NSString.class]) [self.deletedKeys addObject:key];
        }
    }
    NSArray *hidden = json[@"hidden"];
    if ([hidden isKindOfClass:[NSArray class]]) {
        [self.hiddenKeys removeAllObjects];
        for (NSString *key in hidden) {
            if ([key isKindOfClass:[NSString class]]) [self.hiddenKeys addObject:key];
        }
    }
    // The system-keyboard control is now a persistent, editable overlay.
    [self.hiddenKeys removeObject:@"keyboard"];
    [self.deletedKeys removeObject:@"keyboard"];
    if (self.bindings[@"keyboard"] == nil) {
        self.bindings[@"keyboard"] = @"键盘";
    }
    if (self.positions[@"keyboard"] == nil) {
        self.positions[@"keyboard"] = @{ @"x" : @0.66, @"y" : @0.12,
                                         @"size" : @0.075, @"width" : @0.075 };
    }
    if (self.bindings[@"move"] == nil) {
        self.bindings[@"move"] = @"移动";
    }
    if (self.positions[@"move"] == nil) {
        self.positions[@"move"] = @{ @"x" : @0.16, @"y" : @0.78, @"size" : @0.30 };
    }
}

- (void)addKey:(NSString *)key label:(NSString *)label {
    if (key.length == 0) {
        return;
    }
    if ([key isEqualToString:@"keyboard"]) {
        // The keyboard control ships hidden by default; adding it from the
        // picker means making that control visible and placing it.
        self.bindings[key] = label.length > 0 ? label : @"系统键盘";
        [self.deletedKeys removeObject:key];
        [self.hiddenKeys removeObject:key];
        if (self.positions[key] == nil) {
            self.positions[key] = @{ @"x" : @0.50, @"y" : @0.50,
                                      @"size" : @0.075, @"width" : @0.075 };
        }
        return;
    }
    if ([self.deletedKeys containsObject:key]) {
        [self.deletedKeys removeObject:key];
        return;
    }
    if (self.bindings[key] != nil) {
        return;
    }
    self.bindings[key] = label.length > 0 ? label : key;
    self.positions[key] = @{ @"x" : @0.50, @"y" : @0.50, @"size" : @0.12, @"width" : @0.12 };
}

- (NSString *)addMenuKey:(NSString *)key label:(NSString *)label screen:(NSInteger)screen {
    NSString *screenName = screen == 1 ? @"inventory" : @"pause";
    NSString *identifier = [NSString stringWithFormat:@"menu.%@.%@",
                            screenName, NSUUID.UUID.UUIDString.lowercaseString];
    NSDictionary *item = @{@"id": identifier, @"screen": screenName,
                           @"label": label.length > 0 ? label : key,
                           @"x": @0.50, @"y": @0.30,
                           @"size": @0.12, @"width": @0.12};
    [self.menuKeys addObject:[item mutableCopy]];
    self.positions[identifier] = @{@"x": @0.50, @"y": @0.30,
                                   @"size": @0.12, @"width": @0.12};
    return identifier;
}

- (BOOL)isMenuCanvasKey:(NSString *)key {
    for (NSDictionary *item in self.menuKeys) {
        if ([item[@"id"] isEqual:key]) return YES;
    }
    return NO;
}

- (NSString *)labelForCanvasKey:(NSString *)key {
    for (NSDictionary *item in self.menuKeys) {
        if ([item[@"id"] isEqual:key]) return item[@"label"];
    }
    return self.bindings[key] ?: key;
}

- (BOOL)touchesControlAtPoint:(CGPoint)point inSize:(CGSize)size {
    if (size.width < 1.0 || size.height < 1.0) return NO;
    CGFloat scale = MAX(0.5, MIN(2.0, self.buttonSize));
    // A dynamic joystick may be started anywhere in its half of the lower
    // screen, while the saved `move` rect only names its resting place.
    BOOL joystickSide = self.leftHanded ? point.x > size.width * 0.5
                                       : point.x < size.width * 0.5;
    if (self.dynamicJoystick && joystickSide && point.y > size.height * 0.35) {
        return YES;
    }
    for (NSString *key in self.positions) {
        if ([self.hiddenKeys containsObject:key] || [self.deletedKeys containsObject:key]) continue;
        if (NCLRIsMenuKey(key)) continue;
        NSDictionary *position = self.positions[key];
        if (![position isKindOfClass:NSDictionary.class]) continue;
        CGFloat x = [position[@"x"] doubleValue];
        CGFloat y = [position[@"y"] doubleValue];
        CGFloat side = [position[@"size"] doubleValue];
        CGFloat width = [position[@"width"] doubleValue];
        if (width <= 0.0) width = side;
        CGFloat w = MAX(width, side) * size.height * scale;
        CGFloat h = side * size.height * scale;
        CGFloat cx = (self.leftHanded ? 1.0 - x : x) * size.width;
        CGFloat cy = y * size.height;
        CGRect box = CGRectInset(CGRectMake(cx - w * 0.5, cy - h * 0.5, w, h), -6.0, -6.0);
        if (CGRectContainsPoint(box, point)) return YES;
    }
    return NO;
}

- (void)resetLayout {
    [self.deletedKeys removeAllObjects];
    [self.menuKeys removeAllObjects];
    self.positions = [@{
        NCLRInventoryEscape : @{@"x": @0.057, @"y": @0.066, @"size": @0.092},
        NCLRPauseEscape : @{@"x": @0.057, @"y": @0.066, @"size": @0.092},
        NCLRInventoryKeyboard : @{@"x": @0.18, @"y": @0.066, @"size": @0.092},
        NCLRPauseKeyboard : @{@"x": @0.18, @"y": @0.066, @"size": @0.092},
        @"forward" : @{ @"x" : @0.10, @"y" : @0.80, @"size" : @0.10 },
        @"back" : @{ @"x" : @0.16, @"y" : @0.88, @"size" : @0.08 },
        @"left" : @{ @"x" : @0.07, @"y" : @0.88, @"size" : @0.08 },
        @"right" : @{ @"x" : @0.20, @"y" : @0.74, @"size" : @0.08 },
        @"jump" : @{ @"x" : @0.86, @"y" : @0.78, @"size" : @0.15 },
        @"sneak" : @{ @"x" : @0.72, @"y" : @0.88, @"size" : @0.09 },
        @"sprint" : @{ @"x" : @0.30, @"y" : @0.90, @"size" : @0.07 },
        @"attack" : @{ @"x" : @0.93, @"y" : @0.62, @"size" : @0.13 },
        @"use" : @{ @"x" : @0.78, @"y" : @0.64, @"size" : @0.12 },
        @"inventory" : @{ @"x" : @0.76, @"y" : @0.12, @"size" : @0.065 },
        @"chat" : @{ @"x" : @0.84, @"y" : @0.12, @"size" : @0.065 },
        @"pause" : @{ @"x" : @0.92, @"y" : @0.12, @"size" : @0.065 },
        @"settings" : @{ @"x" : @0.68, @"y" : @0.12, @"size" : @0.060 },
        @"debug" : @{ @"x" : @0.60, @"y" : @0.12, @"size" : @0.055 },
        @"perspective" : @{ @"x" : @0.52, @"y" : @0.12, @"size" : @0.055 },
        @"offhand" : @{ @"x" : @0.44, @"y" : @0.12, @"size" : @0.060 },
        @"shield" : @{ @"x" : @0.36, @"y" : @0.12, @"size" : @0.060 },
        @"keyboard" : @{ @"x" : @0.66, @"y" : @0.12, @"size" : @0.065 },
        @"move" : @{ @"x" : @0.14, @"y" : @0.74, @"size" : @0.28 },
    } mutableCopy];
    [self.hiddenKeys setSet:[NSSet setWithArray:@[@"settings", @"debug", @"perspective", @"offhand", @"shield"]]];
    [self.swipeThroughKeys removeAllObjects];
}

- (BOOL)isHidden:(NSString *)key {
    return [self.hiddenKeys containsObject:key];
}

- (void)setHidden:(BOOL)hidden forKey:(NSString *)key {
    if (key.length == 0) return;
    if (hidden) {
        [self.hiddenKeys addObject:key];
    } else {
        [self.hiddenKeys removeObject:key];
    }
}

- (void)applyPreset:(NSString *)preset {
    NSDictionary *inventoryEscape = self.positions[NCLRInventoryEscape];
    NSDictionary *pauseEscape = self.positions[NCLRPauseEscape];
    NSDictionary *inventoryKeyboard = self.positions[NCLRInventoryKeyboard];
    NSDictionary *pauseKeyboard = self.positions[NCLRPauseKeyboard];
    if ([preset isEqualToString:@"classic"]) {
        self.positions = [@{
            @"forward" : @{ @"x" : @0.13, @"y" : @0.76, @"size" : @0.16 },
            @"back" : @{ @"x" : @0.24, @"y" : @0.86, @"size" : @0.10 },
            @"left" : @{ @"x" : @0.08, @"y" : @0.86, @"size" : @0.10 },
            @"right" : @{ @"x" : @0.24, @"y" : @0.66, @"size" : @0.10 },
            @"jump" : @{ @"x" : @0.92, @"y" : @0.78, @"size" : @0.16 },
            @"sneak" : @{ @"x" : @0.81, @"y" : @0.88, @"size" : @0.10 },
            @"sprint" : @{ @"x" : @0.72, @"y" : @0.78, @"size" : @0.10 },
            @"attack" : @{ @"x" : @0.80, @"y" : @0.62, @"size" : @0.16 },
            @"use" : @{ @"x" : @0.92, @"y" : @0.48, @"size" : @0.16 },
            @"inventory" : @{ @"x" : @0.72, @"y" : @0.95, @"size" : @0.08 },
            @"chat" : @{ @"x" : @0.84, @"y" : @0.12, @"size" : @0.065 },
            @"pause" : @{ @"x" : @0.92, @"y" : @0.12, @"size" : @0.065 },
            @"settings" : @{ @"x" : @0.68, @"y" : @0.12, @"size" : @0.060 },
            @"debug" : @{ @"x" : @0.60, @"y" : @0.12, @"size" : @0.055 },
            @"perspective" : @{ @"x" : @0.52, @"y" : @0.12, @"size" : @0.055 },
            @"offhand" : @{ @"x" : @0.44, @"y" : @0.12, @"size" : @0.060 },
            @"shield" : @{ @"x" : @0.36, @"y" : @0.12, @"size" : @0.060 },
            @"keyboard" : @{ @"x" : @0.66, @"y" : @0.12, @"size" : @0.065 },
            @"move" : @{ @"x" : @0.16, @"y" : @0.78, @"size" : @0.30 },
        } mutableCopy];
        [self.hiddenKeys removeAllObjects];
    } else {
        [self resetLayout];
        if ([preset isEqualToString:@"minimal"]) {
            [self.hiddenKeys addObjectsFromArray:@[@"chat", @"inventory"]];
        }
    }
    if (inventoryEscape) self.positions[NCLRInventoryEscape] = inventoryEscape;
    if (pauseEscape) self.positions[NCLRPauseEscape] = pauseEscape;
    if (inventoryKeyboard) self.positions[NCLRInventoryKeyboard] = inventoryKeyboard;
    if (pauseKeyboard) self.positions[NCLRPauseKeyboard] = pauseKeyboard;
}

- (void)save {
    [self saveWithError:nil];
}

- (BOOL)saveWithError:(NSError **)error {
    NSDictionary *json = @{
        @"layoutVersion" : @(self.layoutVersion),
        @"buttonSize" : @(self.buttonSize),
        @"opacity" : @(self.opacity),
        @"touchMode" : self.touchMode ?: @"crosshair",
        @"splitControls" : @(self.splitControls),
        @"dynamicJoystick" : @(self.dynamicJoystick),
        @"virtualMouse" : @(self.virtualMouse),
        @"leftHanded" : @(self.leftHanded),
        @"joystickSprint" : @(self.joystickSprint),
        @"sensitivity" : @(self.sensitivity),
        @"joystickDeadzone" : @(self.joystickDeadzone),
        @"sprintButton" : @(self.sprintButton),
        @"buttonStyle" : @(self.buttonStyle),
        @"iconLabels" : @(self.iconLabels),
        @"hidden" : self.hiddenKeys.allObjects ?: @[],
        @"deletedKeys" : self.deletedKeys.allObjects ?: @[],
        @"menuKeys" : self.menuKeys ?: @[],
        @"bindings" : self.bindings ?: @{},
        @"layout" : self.positions ?: @{},
        @"triggerModes" : self.triggerModes ?: @{},
        @"swipeThrough" : self.swipeThroughKeys.allObjects ?: @[],
    };
    NSData *data = [NSJSONSerialization dataWithJSONObject:json
                                                   options:NSJSONWritingPrettyPrinted
                                                     error:error];
    return data && [data writeToFile:self.path options:NSDataWritingAtomic error:error];
}
@end

static void NCLRVirtualMouseLog(NSString *format, ...) {
    va_list arguments;
    va_start(arguments, format);
    NSString *message = [[NSString alloc] initWithFormat:format arguments:arguments];
    va_end(arguments);
    NCLRLog(@"virtual mouse: %@", message);
    fprintf(stderr, "NCLR virtual mouse: %s\n", message.UTF8String);
    fflush(stderr);
}

@implementation NCLRVirtualMouse

// Drag mode ("virtual mouse"): a one-finger drag moves the game's cursor and
// turns the view, while the game's normal on-screen mapping stays visible and
// keeps every touch. It is not an overlay: the recognizer is on the game's
// window and `cancelsTouchesInView = NO`, so the joystick, buttons and the
// built-in look area still receive the same finger. A drag that starts on one
// of those controls leaves the camera to the game; a drag in the look area is
// sent here and the engine suppresses its own look for that finger, so the
// view turns exactly once.
+ (instancetype)shared {
    static NCLRVirtualMouse *mouse;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ mouse = [[NCLRVirtualMouse alloc] init]; });
    return mouse;
}

- (void)start {
    if (!NCLRVirtualMouseMode) {
        [self stop];
        return;
    }
    NCLRVirtualMouseLog(@"start");
    self.cameraDrag = NO;
    horizon_ios_set_virtual_mouse(0);
    if (self.attachTimer) return;
    self.attachTimer = [NSTimer timerWithTimeInterval:0.5
                                               target:self
                                             selector:@selector(attach)
                                             userInfo:nil
                                              repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:self.attachTimer forMode:NSRunLoopCommonModes];
    [self attach];
    __weak typeof(self) weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(1.5 * NSEC_PER_SEC)),
                   dispatch_get_main_queue(), ^{
        [weakSelf attach];
    });
}

- (void)refresh {
    if (NCLRVirtualMouseMode) {
        [self start];
    } else {
        [self stop];
    }
}

- (void)stop {
    [self.attachTimer invalidate];
    self.attachTimer = nil;
    if (self.pan) {
        [self.pan.view removeGestureRecognizer:self.pan];
        self.pan = nil;
    }
    self.hostWindow = nil;
    self.gameView = nil;
    self.cameraDrag = NO;
    horizon_ios_set_virtual_mouse(0);
}

/// The winit view of the game in a visible window. A previous run's window
/// stays in the scene after Quit Game but hidden, so it must not win.
- (UIView *)gameView {
    UIView *game = NCLRFindGameView(NCLRGameWindow());
    if (game) return game;
    UIView *fallback = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *candidate in ((UIWindowScene *)scene).windows) {
            if (candidate.hidden || candidate.alpha < 0.01) continue;
            UIView *found = NCLRFindGameView(candidate);
            if (!found) continue;
            if (candidate.isKeyWindow) return found;
            if (!fallback) fallback = found;
        }
    }
    return fallback;
}

- (void)attach {
    if (!NCLRVirtualMouseMode) {
        [self stop];
        return;
    }
    UIView *game = [self gameView];
    static NSInteger misses;
    UIWindow *window = game.window;
    if (!game || !window) {
        if (misses++ % 10 == 0) {
            NCLRVirtualMouseLog(@"no game view yet (#%ld)", (long)misses);
        }
        return;
    }
    misses = 0;
    // A second finger can make a one-touch pan fail without a final callback;
    // the engine must not stay in "virtual look" once that drag is gone.
    if (self.cameraDrag && self.pan &&
        (self.pan.state == UIGestureRecognizerStateEnded ||
         self.pan.state == UIGestureRecognizerStateCancelled ||
         self.pan.state == UIGestureRecognizerStateFailed)) {
        self.cameraDrag = NO;
        horizon_ios_set_virtual_mouse(0);
    }
    if (self.hostWindow == window && self.pan && self.pan.view == window) {
        self.gameView = game;
        return;
    }
    if (self.pan.view) [self.pan.view removeGestureRecognizer:self.pan];
    self.pan = [[UIPanGestureRecognizer alloc] initWithTarget:self action:@selector(panned:)];
    self.pan.maximumNumberOfTouches = 1;
    // The game's touch layer must still see every finger. This is what keeps
    // the joystick, buttons and drag-to-look alive beside the cursor.
    self.pan.cancelsTouchesInView = NO;
    self.pan.delegate = self;
    [window addGestureRecognizer:self.pan];
    self.hostWindow = window;
    self.gameView = game;
    NCLRVirtualMouseLog(@"attached window=%@ view=%@ bounds=%.0fx%.0f hostScale=%.2f screenScale=%.2f pixelScale=%.2f",
                        NSStringFromClass(window.class), NSStringFromClass(game.class),
                        game.bounds.size.width, game.bounds.size.height,
                        game.contentScaleFactor,
                        (window.screen ?: UIScreen.mainScreen).scale,
                        [self pixelScaleForView:game]);
}

/// Pixels per point in the game view's coordinate space. The surface is in
/// physical pixels (the engine logged 2622x1206 for an 874x402-point view), so
/// the screen scale is the authority; a winit view may report 1 even on 3x.
- (CGFloat)pixelScaleForView:(UIView *)view {
    UIScreen *screen = view.window.screen ?: UIScreen.mainScreen;
    if (screen.scale > 0.0) return screen.scale;
    CGFloat host = view.contentScaleFactor;
    return host > 0.0 ? host : 1.0;
}

/// The keyboard's own text view is not a game drag.
- (BOOL)gestureRecognizer:(UIGestureRecognizer *)gestureRecognizer
       shouldReceiveTouch:(UITouch *)touch {
    (void)gestureRecognizer;
    if ([touch.view isKindOfClass:UITextView.class]) return NO;
    return YES;
}

- (BOOL)gestureRecognizer:(UIGestureRecognizer *)gestureRecognizer
    shouldRecognizeSimultaneouslyWithGestureRecognizer:(UIGestureRecognizer *)other {
    (void)gestureRecognizer;
    (void)other;
    return YES;
}

- (void)panned:(UIPanGestureRecognizer *)pan {
    UIView *view = self.gameView ?: pan.view;
    if (!view) return;
    CGSize size = view.bounds.size;
    if (size.width < 1.0 || size.height < 1.0) return;
    CGPoint point = [pan locationInView:view];
    CGPoint translation = [pan translationInView:view];
    [pan setTranslation:CGPointZero inView:view];
    if (pan.state == UIGestureRecognizerStateBegan) {
        // A drag from the joystick or a button belongs to that control: leave
        // the camera alone, or every forward push would also turn the view.
        BOOL control = [NCLRKeymap.shared touchesControlAtPoint:point inSize:size];
        self.cameraDrag = !control;
        horizon_ios_set_virtual_mouse(self.cameraDrag ? 1 : 0);
        NCLRVirtualMouseLog(@"drag began control=%d camera=%d at %.0f,%.0f",
                            control, self.cameraDrag, point.x, point.y);
    }
    BOOL ending = pan.state == UIGestureRecognizerStateEnded ||
                  pan.state == UIGestureRecognizerStateCancelled ||
                  pan.state == UIGestureRecognizerStateFailed;
    CGFloat scale = [self pixelScaleForView:view];
    CGFloat sensitivity = NCLRMouseSensitivity;
    CGFloat dx = self.cameraDrag ? translation.x * scale * sensitivity : 0.0;
    CGFloat dy = self.cameraDrag ? translation.y * scale * sensitivity : 0.0;
    CGPoint pixel = CGPointMake(point.x * scale, (size.height - point.y) * scale);
    horizon_ios_hardware_mouse_motion(dx, -dy, pixel.x, pixel.y);
    if (ending) {
        horizon_ios_set_virtual_mouse(0);
        self.cameraDrag = NO;
    }
}
@end

#pragma mark - Store

@interface NCLRStore : NSObject
@property (nonatomic, strong) NSMutableArray<NCLRVersion *> *versions;
@property (nonatomic, strong) NSMutableArray<NCLRMod *> *mods;
@property (nonatomic, copy) NSString *selectedVersion;
@property (nonatomic, copy) NSString *clientId;
+ (instancetype)shared;
- (void)save;
- (NCLRVersion *)selected;
- (void)selectVersion:(NCLRVersion *)version;
- (NCLRVersion *)addVersionNamed:(NSString *)name game:(NSString *)game loader:(NSString *)loader;
- (void)deleteVersion:(NCLRVersion *)version;
- (void)reloadMods;
- (void)migrateLegacyMods;
- (BOOL)importModAtURL:(NSURL *)url error:(NSString **)error;
- (void)deleteMod:(NCLRMod *)mod;
- (void)setMod:(NCLRMod *)mod enabled:(BOOL)enabled;
- (NSString *)versionsDirectory;
- (NSString *)modsDirectory;
- (NSString *)configPath;
@end

@implementation NCLRStore
+ (instancetype)shared {
    static NCLRStore *store;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ store = [[NCLRStore alloc] init]; });
    return store;
}

- (instancetype)init {
    self = [super init];
    if (self) {
        _versions = [NSMutableArray array];
        _mods = [NSMutableArray array];
        [self load];
    }
    return self;
}

- (NSString *)versionsDirectory {
    NSString *path = [NCLRDocuments() stringByAppendingPathComponent:@"versions"];
    NCLRCreateDirectory(path);
    return path;
}

- (NSString *)modsDirectory {
    // Horizon reads content mods from `horizon-mods`, not the old `mods`
    // folder. Keep the launcher's import destination in sync with the engine.
    NSString *path = [NCLRDocuments() stringByAppendingPathComponent:@"horizon-mods"];
    NCLRCreateDirectory(path);
    return path;
}

- (NSString *)configPath {
    return [NCLRDocuments() stringByAppendingPathComponent:@"nclr-launcher.json"];
}

- (void)load {
    NSString *savedClientId = [[NSUserDefaults standardUserDefaults] stringForKey:kNCLRClientKey];
    self.clientId = savedClientId.length > 0 ? savedClientId : kNCLRDefaultClientID;
    NSData *data = [NSData dataWithContentsOfFile:self.configPath];
    NSDictionary *json = nil;
    if (data.length > 0) {
        json = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    }
    if ([json isKindOfClass:[NSDictionary class]]) {
        for (NSDictionary *item in json[@"versions"] ?: @[]) {
            if ([item isKindOfClass:[NSDictionary class]]) {
                [self.versions addObject:[NCLRVersion fromDictionary:item]];
            }
        }
        self.selectedVersion = NCLRString(json[@"selectedVersion"]) ?: @"";
    }
    if (self.versions.count == 0) {
        NCLRVersion *version = [[NCLRVersion alloc] init];
        version.identifier = @"26.3";
        version.name = @"Minecraft 26.3";
        version.gameVersion = @"26.3";
        version.loader = @"Vanilla";
        version.installed = NO;
        [self.versions addObject:version];
        self.selectedVersion = version.identifier;
        [self save];
    }
    if (self.selectedVersion.length == 0) {
        self.selectedVersion = self.versions.firstObject.identifier;
    }
    [self migrateLegacyMods];
    [self reloadMods];
}

- (void)save {
    NSMutableArray *items = [NSMutableArray array];
    for (NCLRVersion *version in self.versions) {
        [items addObject:[version dictionary]];
    }
    NSDictionary *json = @{
        @"versions" : items,
        @"selectedVersion" : self.selectedVersion ?: @"",
    };
    NSData *data = [NSJSONSerialization dataWithJSONObject:json options:NSJSONWritingPrettyPrinted error:nil];
    [data writeToFile:self.configPath atomically:YES];
    [[NSUserDefaults standardUserDefaults] setObject:self.clientId ?: @"" forKey:kNCLRClientKey];
}

- (NCLRVersion *)selected {
    for (NCLRVersion *version in self.versions) {
        if ([version.identifier isEqualToString:self.selectedVersion]) {
            return version;
        }
    }
    return self.versions.firstObject;
}

- (void)selectVersion:(NCLRVersion *)version {
    self.selectedVersion = version.identifier;
    [self save];
}

- (NCLRVersion *)addVersionNamed:(NSString *)name game:(NSString *)game loader:(NSString *)loader {
    NSString *base = name.length > 0 ? name : game;
    NSString *identifier = [[base lowercaseString]
        stringByReplacingOccurrencesOfString:@" " withString:@"-"];
    identifier = [[identifier componentsSeparatedByCharactersInSet:
        [[NSCharacterSet alphanumericCharacterSet] invertedSet]] componentsJoinedByString:@"-"];
    if (identifier.length == 0) {
        identifier = [NSString stringWithFormat:@"version-%lu", (unsigned long)self.versions.count + 1];
    }
    NCLRVersion *version = [[NCLRVersion alloc] init];
    version.identifier = identifier;
    version.name = name.length > 0 ? name : [NSString stringWithFormat:@"Minecraft %@", game];
    version.gameVersion = game.length > 0 ? game : @"26.3";
    version.loader = loader.length > 0 ? loader : @"Vanilla";
    version.installed = NO;
    [self.versions addObject:version];
    NCLRCreateDirectory([[self versionsDirectory] stringByAppendingPathComponent:identifier]);
    [self save];
    return version;
}

- (void)deleteVersion:(NCLRVersion *)version {
    [self.versions removeObject:version];
    if ([self.selectedVersion isEqualToString:version.identifier]) {
        self.selectedVersion = self.versions.firstObject.identifier ?: @"";
    }
    [self save];
}

- (void)migrateLegacyMods {
    NSString *legacy = [NCLRDocuments() stringByAppendingPathComponent:@"mods"];
    NSArray<NSString *> *files = [[NSFileManager defaultManager]
        contentsOfDirectoryAtPath:legacy error:nil];
    for (NSString *file in files) {
        if (![file.pathExtension.lowercaseString isEqualToString:@"hmod"]) {
            continue;
        }
        NSString *destination = [self.modsDirectory stringByAppendingPathComponent:file];
        if (![[NSFileManager defaultManager] fileExistsAtPath:destination]) {
            [[NSFileManager defaultManager] copyItemAtPath:[legacy stringByAppendingPathComponent:file]
                                                    toPath:destination error:nil];
        }
    }
}

- (void)reloadMods {
    [self.mods removeAllObjects];
    NSArray<NSString *> *files = [[NSFileManager defaultManager]
        contentsOfDirectoryAtPath:self.modsDirectory error:nil];
    NSDictionary *enabled = [[NSUserDefaults standardUserDefaults] dictionaryForKey:@"NCLRModsEnabled"] ?: @{};
    NSDictionary *switches = NCLRReadModSwitches();
    for (NSString *file in files) {
        NSString *extension = file.pathExtension.lowercaseString;
        if (![extension isEqualToString:@"hmod"]) {
            continue;
        }
        NSString *path = [self.modsDirectory stringByAppendingPathComponent:file];
        NSDictionary *attributes = [[NSFileManager defaultManager] attributesOfItemAtPath:path error:nil];
        NCLRMod *mod = [[NCLRMod alloc] init];
        mod.name = file;
        mod.path = path;
        mod.size = [attributes[NSFileSize] unsignedLongLongValue];
        mod.identifier = NCLRModIdentifier(path) ?: file.stringByDeletingPathExtension;
        NSNumber *gameSwitch = switches[mod.identifier];
        mod.enabled = gameSwitch != nil ? gameSwitch.boolValue : [enabled[file] boolValue];
        [self.mods addObject:mod];
    }
    [self.mods sortUsingComparator:^NSComparisonResult(NCLRMod *a, NCLRMod *b) {
        return [a.name localizedCaseInsensitiveCompare:b.name];
    }];
}

- (BOOL)importModAtURL:(NSURL *)url error:(NSString **)error {
    if (![url.pathExtension.lowercaseString isEqualToString:@"hmod"]) {
        if (error) {
            *error = @"Horizon 只加载 .hmod 模组；Java .jar 需要先用 horizon-port-pack 移植。";
        }
        return NO;
    }
    BOOL scoped = [url startAccessingSecurityScopedResource];
    NSString *destination = [self.modsDirectory stringByAppendingPathComponent:url.lastPathComponent];
    [[NSFileManager defaultManager] removeItemAtPath:destination error:nil];
    NSError *copyError = nil;
    BOOL ok = [[NSFileManager defaultManager] copyItemAtURL:url toURL:[NSURL fileURLWithPath:destination]
                                                       error:&copyError];
    if (scoped) {
        [url stopAccessingSecurityScopedResource];
    }
    if (!ok && error) {
        *error = copyError.localizedDescription ?: @"无法导入模组";
    }
    if (ok) {
        [self reloadMods];
        for (NCLRMod *mod in self.mods) {
            if ([mod.name isEqualToString:url.lastPathComponent]) {
                [self setMod:mod enabled:YES];
                break;
            }
        }
    }
    return ok;
}

- (void)deleteMod:(NCLRMod *)mod {
    NCLRWriteModSwitch(mod.identifier, NO, YES);
    [[NSFileManager defaultManager] removeItemAtPath:mod.path error:nil];
    [self reloadMods];
}

- (void)setMod:(NCLRMod *)mod enabled:(BOOL)enabled {
    NSMutableDictionary *values = [[[NSUserDefaults standardUserDefaults]
        dictionaryForKey:@"NCLRModsEnabled"] mutableCopy] ?: [NSMutableDictionary dictionary];
    values[mod.name] = @(enabled);
    [[NSUserDefaults standardUserDefaults] setObject:values forKey:@"NCLRModsEnabled"];
    NCLRWriteModSwitch(mod.identifier, enabled, NO);
    mod.enabled = enabled;
}
@end

#pragma mark - Auth

static NSString *NCLRTextureCache(NSString *uuid, NSString *filename) {
    if (uuid.length != 32 ||
        [uuid rangeOfCharacterFromSet:[[NSCharacterSet characterSetWithCharactersInString:
            @"0123456789abcdefABCDEF"] invertedSet]].location != NSNotFound) return nil;
    NSString *directory = NSTemporaryDirectory();
    return [directory stringByAppendingPathComponent:[NSString stringWithFormat:@"nclr-%@-%@", uuid, filename]];
}

static NSDictionary *NCLRReadAppearance(NSString *uuid) {
    if (uuid.length == 0) return nil;
    NSData *data = [NSData dataWithContentsOfFile:[NCLRDocuments() stringByAppendingPathComponent:@".nclr-appearance.json"]];
    id profile = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    return [profile isKindOfClass:NSDictionary.class] && [profile[@"id"] isEqualToString:uuid] ? profile : nil;
}

static void NCLRSaveAppearance(NSDictionary *profile) {
    NSDictionary *appearance = @{
        @"id": profile[@"id"], @"skins": profile[@"skins"] ?: @[], @"capes": profile[@"capes"] ?: @[]
    };
    NSData *data = [NSJSONSerialization dataWithJSONObject:appearance options:0 error:nil];
    [data writeToFile:[NCLRDocuments() stringByAppendingPathComponent:@".nclr-appearance.json"] atomically:YES];
}

static NSDictionary *NCLRActiveTexture(NSDictionary *profile, NSString *key) {
    id values = profile[key];
    if (![values isKindOfClass:NSArray.class]) return nil;
    for (id entry in values) {
        if ([entry isKindOfClass:NSDictionary.class] && [entry[@"state"] isEqual:@"ACTIVE"]) return entry;
    }
    return nil;
}

#pragma mark - Skin library

// Skins the player imported, beside the game in `Documents/skins`, with the
// chosen one in `index.json`. A premium account uploads the file to Microsoft
// when it is applied; an offline account only records it in its own JSON, so
// the engine reads it through HORIZON_OFFLINE_SKIN at launch.
static NSString *NCLRSkinsDirectory(void) {
    NSString *directory = [NCLRDocuments() stringByAppendingPathComponent:@"skins"];
    [[NSFileManager defaultManager] createDirectoryAtPath:directory
                              withIntermediateDirectories:YES attributes:nil error:nil];
    return directory;
}

static NSString *NCLRSkinIndexPath(void) {
    return [NCLRSkinsDirectory() stringByAppendingPathComponent:@"index.json"];
}

static NSMutableDictionary *NCLRSkinIndex(void) {
    NSData *data = [NSData dataWithContentsOfFile:NCLRSkinIndexPath()];
    id json = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    if ([json isKindOfClass:NSDictionary.class] && [json[@"skins"] isKindOfClass:NSArray.class]) {
        return [NSMutableDictionary dictionaryWithDictionary:@{
            @"skins": [json[@"skins"] mutableCopy] ?: [NSMutableArray array],
            @"active": NCLRString(json[@"active"]) ?: @"",
        }];
    }
    return [NSMutableDictionary dictionaryWithDictionary:
        @{ @"skins": [NSMutableArray array], @"active": @"" }];
}

static void NCLRSaveSkinIndex(NSDictionary *index) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:index options:0 error:nil];
    [data writeToFile:NCLRSkinIndexPath() atomically:YES];
}

static NSArray<NSDictionary *> *NCLRSkins(void) {
    return NCLRSkinIndex()[@"skins"] ?: @[];
}

static NSDictionary *NCLRSkinWithId(NSString *identifier) {
    if (identifier.length == 0) return nil;
    for (NSDictionary *skin in NCLRSkins()) {
        if ([NCLRString(skin[@"id"]) isEqualToString:identifier]) return skin;
    }
    return nil;
}

static NSDictionary *NCLRActiveSkin(void) {
    NSDictionary *skin = NCLRSkinWithId(NCLRString(NCLRSkinIndex()[@"active"]) ?: @"");
    return skin ?: NCLRSkins().firstObject;
}

static NSString *NCLRSkinPath(NSDictionary *skin) {
    NSString *file = NCLRString(skin[@"file"]);
    if (file.length == 0) file = NCLRString(skin[@"id"]);
    if (file.length == 0) return nil;
    return [NCLRSkinsDirectory() stringByAppendingPathComponent:file];
}

static BOOL NCLRSkinIsSlim(NSDictionary *skin) {
    return [NCLRString(skin[@"variant"]).lowercaseString isEqualToString:@"slim"];
}

static BOOL NCLRSkinPngIsValid(NSData *data) {
    UIImage *image = data ? [UIImage imageWithData:data] : nil;
    CGImageRef cg = image.CGImage;
    if (!cg) return NO;
    size_t width = CGImageGetWidth(cg);
    size_t height = CGImageGetHeight(cg);
    return width == 64 && (height == 64 || height == 32);
}

static UIImage *NCLRSkinHeadImage(UIImage *skin) {
    CGImageRef cg = skin.CGImage;
    if (!cg) return nil;
    CGFloat unit = CGImageGetWidth(cg) / 64.0;
    CGRect rect = CGRectMake(8.0 * unit, 8.0 * unit, 8.0 * unit, 8.0 * unit);
    CGImageRef head = CGImageCreateWithImageInRect(cg, rect);
    if (!head) return nil;
    UIImage *image = [UIImage imageWithCGImage:head];
    CGImageRelease(head);
    return image;
}

static void NCLRSetActiveSkin(NSString *identifier) {
    NSMutableDictionary *index = NCLRSkinIndex();
    index[@"active"] = identifier ?: @"";
    NCLRSaveSkinIndex(index);
}

static BOOL NCLRUpdateSkinVariant(NSString *identifier, BOOL slim) {
    NSMutableDictionary *index = NCLRSkinIndex();
    NSMutableArray *skins = index[@"skins"];
    for (NSInteger position = 0; position < (NSInteger)skins.count; position++) {
        if (![NCLRString(skins[position][@"id"]) isEqualToString:identifier]) continue;
        NSMutableDictionary *skin = [skins[position] mutableCopy];
        skin[@"variant"] = slim ? @"slim" : @"classic";
        skins[position] = skin;
        index[@"skins"] = skins;
        NCLRSaveSkinIndex(index);
        return YES;
    }
    return NO;
}

static BOOL NCLRApplySkinToOfflineProfile(NSDictionary *skin) {
    NSDictionary *profile = NCLRActiveOfflineProfile();
    NSString *file = NCLRString(profile[@"file"]);
    if (file.length == 0) return NO;
    NSString *path = [NCLROfflineDirectory() stringByAppendingPathComponent:file];
    NSData *data = [NSData dataWithContentsOfFile:path];
    id json = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    NSMutableDictionary *account = [json isKindOfClass:NSDictionary.class]
        ? [json mutableCopy] : [NSMutableDictionary dictionary];
    account[@"skin"] = NCLRSkinPath(skin) ?: @"";
    account[@"slim"] = @(NCLRSkinIsSlim(skin));
    NSData *out = [NSJSONSerialization dataWithJSONObject:account options:0 error:nil];
    return out && [out writeToFile:path atomically:YES];
}

static void NCLRCacheSkinForPremium(NSString *uuid, NSDictionary *skin) {
    if (uuid.length != 32) return;
    NSString *source = NCLRSkinPath(skin);
    NSString *cache = NCLRTextureCache(uuid, @"skin.png");
    if (source.length && cache.length) {
        [[NSFileManager defaultManager] removeItemAtPath:cache error:nil];
        [[NSFileManager defaultManager] copyItemAtPath:source toPath:cache error:nil];
    }
    NSMutableDictionary *appearance = [NCLRReadAppearance(uuid) mutableCopy]
        ?: [NSMutableDictionary dictionaryWithDictionary:
            @{ @"id": uuid, @"skins": @[], @"capes": @[] }];
    appearance[@"skins"] = @[@{
        @"state": @"ACTIVE",
        @"variant": NCLRSkinIsSlim(skin) ? @"slim" : @"classic",
        @"url": @"",
    }];
    NCLRSaveAppearance(appearance);
}

static NSData *NCLRSkinMultipartBody(NSString *boundary, NSString *variant, NSData *png) {
    NSMutableData *body = [NSMutableData data];
    [body appendData:[[NSString stringWithFormat:
        @"--%@\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n%@\r\n",
        boundary, variant] dataUsingEncoding:NSUTF8StringEncoding]];
    [body appendData:[[NSString stringWithFormat:
        @"--%@\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n",
        boundary] dataUsingEncoding:NSUTF8StringEncoding]];
    [body appendData:png];
    [body appendData:[[NSString stringWithFormat:@"\r\n--%@--\r\n", boundary]
        dataUsingEncoding:NSUTF8StringEncoding]];
    return body;
}

static void NCLRFetchTexture(NSDictionary *entry, void (^completion)(UIImage *)) {
    NSString *source = NCLRString(entry[@"url"]);
    NSURLComponents *parts = source ? [NSURLComponents componentsWithString:source] : nil;
    if (![parts.host.lowercaseString isEqualToString:@"textures.minecraft.net"] ||
        ![parts.path hasPrefix:@"/texture/"] || parts.user || parts.password || parts.port) {
        completion(nil);
        return;
    }
    parts.scheme = @"https";
    NSURLRequest *request = [NSURLRequest requestWithURL:parts.URL
        cachePolicy:NSURLRequestReturnCacheDataElseLoad timeoutInterval:12];
    [[NSURLSession.sharedSession dataTaskWithRequest:request
        completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
        UIImage *texture = !error && [(NSHTTPURLResponse *)response statusCode] == 200 && data.length < 1024 * 1024
            ? [UIImage imageWithData:data] : nil;
        dispatch_async(dispatch_get_main_queue(), ^{ completion(texture); });
    }] resume];
}

typedef void (^NCLRAuthCompletion)(NSString *token, NSString *name, NSString *error);

@interface NCLRAuth : NSObject <ASWebAuthenticationPresentationContextProviding>
+ (instancetype)shared;
- (void)startWithBrowserClientId:(NSString *)clientId
                       presenter:(UIViewController *)presenter
                      completion:(NCLRAuthCompletion)completion;
- (void)startWithClientId:(NSString *)clientId
                presenter:(UIViewController *)presenter
               completion:(NCLRAuthCompletion)completion;
- (void)logout;
- (void)fetchProfileWithToken:(NSString *)token completion:(NCLRAuthCompletion)completion;
- (void)refreshAppearance:(void (^)(NSDictionary *profile))completion;
- (void)uploadSkinData:(NSData *)png
               variant:(NSString *)variant
            completion:(void (^)(NSString *error))completion;
@property (nonatomic, copy) NSString *token;
@property (nonatomic, copy) NSString *name;
@property (nonatomic, assign) BOOL developerPremium;
@property (nonatomic, copy) NSString *avatarURL;
@property (nonatomic, copy) NSString *uuid;
@property (nonatomic, copy) NSDictionary *offlineProfile;
@property (nonatomic, strong) ASWebAuthenticationSession *session;
@property (nonatomic, weak) UIViewController *presenter;
@property (nonatomic, strong) SFSafariViewController *authSafari;
@property (nonatomic, copy) void (^progressHandler)(CGFloat fraction, NSString *status);
@end

@implementation NCLRAuth
+ (instancetype)shared {
    static NCLRAuth *auth;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ auth = [[NCLRAuth alloc] init]; });
    return auth;
}

- (void)reportProgress:(CGFloat)fraction status:(NSString *)status {
    void (^handler)(CGFloat, NSString *) = self.progressHandler;
    if (!handler) return;
    dispatch_async(dispatch_get_main_queue(), ^{ handler(fraction, status); });
}

- (instancetype)init {
    self = [super init];
    if (self) {
        _token = NCLRKeychainRead();
        _name = [[NSUserDefaults standardUserDefaults] stringForKey:kNCLRAccountNameKey];
        if (_token.length > 0) {
            _uuid = [[NSUserDefaults standardUserDefaults] stringForKey:kNCLRAccountUUIDKey];
            _avatarURL = NCLRAvatarURLForName(_name);
        }
        NSString *accountDirectory = NCLROfflineDirectory();
        [[NSFileManager defaultManager] createDirectoryAtPath:accountDirectory
                                  withIntermediateDirectories:YES
                                                   attributes:nil
                                                        error:nil];
        NSString *readme = [accountDirectory stringByAppendingPathComponent:@"README.txt"];
        [NSFileManager.defaultManager removeItemAtPath:readme error:nil];
        if (_token.length == 0) {
            NSDictionary *profile = NCLRActiveOfflineProfile();
            if (profile) {
                _offlineProfile = profile;
                _name = profile[@"name"];
                _uuid = profile[@"uuid"];
            }
        }
        _developerPremium = NO;
    }
    return self;
}

- (void)logout {
    self.token = nil;
    self.name = nil;
    self.uuid = nil;
    self.avatarURL = nil;
    [[NSUserDefaults standardUserDefaults] removeObjectForKey:kNCLRAccountUUIDKey];
    NCLRKeychainWrite(nil);
    [[NSUserDefaults standardUserDefaults] removeObjectForKey:kNCLRAccountNameKey];
    [NSFileManager.defaultManager removeItemAtPath:
        [NCLRDocuments() stringByAppendingPathComponent:@".nclr-appearance.json"] error:nil];
    unsetenv("HORIZON_SESSION_FILE");
    [NSFileManager.defaultManager removeItemAtPath:
        [NCLRDocuments() stringByAppendingPathComponent:@".nclr-session.json"] error:nil];
}

- (void)fail:(NSString *)message presenter:(UIViewController *)presenter completion:(NCLRAuthCompletion)completion {
    dispatch_async(dispatch_get_main_queue(), ^{
        completion(nil, nil, message ?: @"登录失败");
    });
    (void)presenter;
}

- (void)postForm:(NSString *)urlString
           body:(NSString *)body
     completion:(void (^)(NSDictionary *json, NSString *error))completion {
    NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:[NSURL URLWithString:urlString]];
    request.HTTPMethod = @"POST";
    [request setValue:@"application/x-www-form-urlencoded" forHTTPHeaderField:@"Content-Type"];
    request.HTTPBody = [body dataUsingEncoding:NSUTF8StringEncoding];
    [[NSURLSession.sharedSession dataTaskWithRequest:request
        completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
            if (error) {
                completion(nil, error.localizedDescription);
                return;
            }
            NSDictionary *json = data.length > 0
                ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
            if (![json isKindOfClass:[NSDictionary class]]) {
                completion(nil, @"登录服务器返回了无法解析的响应");
                return;
            }
            completion(json, nil);
        }] resume];
}

- (void)postJSON:(NSString *)urlString
            body:(NSDictionary *)body
         headers:(NSDictionary<NSString *, NSString *> *)headers
      completion:(void (^)(NSDictionary *json, NSInteger status, NSString *error))completion {
    NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:[NSURL URLWithString:urlString]];
    request.HTTPMethod = @"POST";
    [request setValue:@"application/json" forHTTPHeaderField:@"Content-Type"];
    [request setValue:@"application/json" forHTTPHeaderField:@"Accept"];
    for (NSString *key in headers) {
        [request setValue:headers[key] forHTTPHeaderField:key];
    }
    request.HTTPBody = [NSJSONSerialization dataWithJSONObject:body options:0 error:nil];
    [[NSURLSession.sharedSession dataTaskWithRequest:request
        completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
            if (error) {
                completion(nil, 0, error.localizedDescription);
                return;
            }
            NSInteger status = [(NSHTTPURLResponse *)response statusCode];
            NSDictionary *json = data.length > 0
                ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
            if (![json isKindOfClass:[NSDictionary class]]) {
                json = @{};
            }
            completion(json, status, nil);
        }] resume];
}

- (ASPresentationAnchor)presentationAnchorForWebAuthenticationSession:
    (ASWebAuthenticationSession *)session {
    return self.presenter.view.window ?: UIWindow.new;
}

- (void)startWithBrowserClientId:(NSString *)clientId
                       presenter:(UIViewController *)presenter
                      completion:(NCLRAuthCompletion)completion {
    if (clientId.length == 0) {
        completion(nil, nil, @"未配置 Azure Client ID");
        return;
    }
    self.presenter = presenter;
    [self reportProgress:0.08 status:@"正在打开 Microsoft 登录页…"];
    unsigned char random[48];
    arc4random_buf(random, sizeof(random));
    NSData *randomData = [NSData dataWithBytes:random length:sizeof(random)];
    NSString *verifier = [randomData base64EncodedStringWithOptions:0];
    verifier = [verifier stringByReplacingOccurrencesOfString:@"+" withString:@"-"];
    verifier = [verifier stringByReplacingOccurrencesOfString:@"/" withString:@"_"];
    verifier = [verifier stringByReplacingOccurrencesOfString:@"=" withString:@""];

    unsigned char digest[CC_SHA256_DIGEST_LENGTH];
    CC_SHA256(verifier.UTF8String, (CC_LONG)strlen(verifier.UTF8String), digest);
    NSData *digestData = [NSData dataWithBytes:digest length:sizeof(digest)];
    NSString *challenge = [digestData base64EncodedStringWithOptions:0];
    challenge = [challenge stringByReplacingOccurrencesOfString:@"+" withString:@"-"];
    challenge = [challenge stringByReplacingOccurrencesOfString:@"/" withString:@"_"];
    challenge = [challenge stringByReplacingOccurrencesOfString:@"=" withString:@""];

    NSURLComponents *components = [NSURLComponents componentsWithString:
        @"https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize"];
    components.queryItems = @[
        [NSURLQueryItem queryItemWithName:@"client_id" value:clientId],
        [NSURLQueryItem queryItemWithName:@"response_type" value:@"code"],
        [NSURLQueryItem queryItemWithName:@"redirect_uri" value:@"nclr://auth"],
        [NSURLQueryItem queryItemWithName:@"scope" value:@"offline_access XboxLive.signin"],
        [NSURLQueryItem queryItemWithName:@"code_challenge" value:challenge],
        [NSURLQueryItem queryItemWithName:@"code_challenge_method" value:@"S256"],
        [NSURLQueryItem queryItemWithName:@"prompt" value:@"select_account"],
    ];
    __weak typeof(self) weakSelf = self;
    ASWebAuthenticationSession *session = [[ASWebAuthenticationSession alloc]
        initWithURL:components.URL
        callbackURLScheme:@"nclr"
        completionHandler:^(NSURL *callbackURL, NSError *error) {
            if (error != nil || callbackURL == nil) {
                dispatch_async(dispatch_get_main_queue(), ^{
                    completion(nil, nil, error.localizedDescription ?: @"登录已取消");
                });
                return;
            }
            NSURLComponents *result = [NSURLComponents componentsWithURL:callbackURL
                                                 resolvingAgainstBaseURL:NO];
            NSMutableDictionary *query = [NSMutableDictionary dictionary];
            for (NSURLQueryItem *item in result.queryItems) {
                if (item.name.length > 0 && item.value.length > 0) query[item.name] = item.value;
            }
            NSString *code = query[@"code"];
            NSString *oauthError = query[@"error_description"] ?: query[@"error"];
            if (code.length == 0) {
                dispatch_async(dispatch_get_main_queue(), ^{
                    completion(nil, nil, oauthError ?: @"登录页没有返回授权码");
                });
                return;
            }
            NSString *body = [NSString stringWithFormat:
                @"grant_type=authorization_code&client_id=%@&code=%@&redirect_uri=%@&code_verifier=%@&scope=%@",
                clientId, code, @"nclr%3A%2F%2Fauth", verifier,
                @"offline_access%20XboxLive.signin"];
            [weakSelf reportProgress:0.35 status:@"已获取授权，正在换取令牌…"];
            [weakSelf postForm:@"https://login.microsoftonline.com/consumers/oauth2/v2.0/token"
                        body:body
                  completion:^(NSDictionary *json, NSString *tokenError) {
                NSString *access = NCLRString(json[@"access_token"]);
                if (tokenError || access.length == 0) {
                    dispatch_async(dispatch_get_main_queue(), ^{
                        completion(nil, nil, tokenError ?: NCLRString(json[@"error_description"]) ?: @"授权码换取令牌失败");
                    });
                    return;
                }
                [weakSelf exchangeMicrosoftToken:access completion:completion];
            }];
        }];
    session.presentationContextProvider = self;
    session.prefersEphemeralWebBrowserSession = NO;
    self.session = session;
    if (![session start]) {
        completion(nil, nil, @"无法启动系统登录浏览器");
    }
}

- (void)startWithClientId:(NSString *)clientId
                presenter:(UIViewController *)presenter
               completion:(NCLRAuthCompletion)completion {
    if (clientId.length == 0) {
        completion(nil, nil, @"请先配置 Azure Client ID");
        return;
    }
    __weak typeof(self) weakSelf = self;
    NSString *body = [NSString stringWithFormat:
        @"client_id=%@&scope=%@",
        clientId,
        @"offline_access%20XboxLive.signin"];
    [self postForm:@"https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode"
             body:body
       completion:^(NSDictionary *json, NSString *error) {
        if (error || json[@"error"]) {
            dispatch_async(dispatch_get_main_queue(), ^{
                completion(nil, nil, error ?: NCLRString(json[@"error_description"]) ?: @"无法开始登录");
            });
            return;
        }
        NSString *deviceCode = NCLRString(json[@"device_code"]);
        NSString *userCode = NCLRString(json[@"user_code"]);
        NSString *verification = NCLRString(json[@"verification_uri"]) ?:
            NCLRString(json[@"verification_url"]);
        NSInteger interval = [json[@"interval"] integerValue];
        if (deviceCode.length == 0 || userCode.length == 0) {
            dispatch_async(dispatch_get_main_queue(), ^{
                completion(nil, nil, @"设备码响应不完整");
            });
            return;
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            UIAlertController *alert = [UIAlertController
                alertControllerWithTitle:@"使用 Microsoft 登录"
                                 message:[NSString stringWithFormat:
                                    @"在浏览器打开登录页，输入代码：\n\n%@", userCode]
                          preferredStyle:UIAlertControllerStyleAlert];
            [alert addAction:[UIAlertAction actionWithTitle:@"复制代码" style:UIAlertActionStyleDefault
                handler:^(UIAlertAction *action) {
                    UIPasteboard.generalPasteboard.string = userCode;
                }]];
            [alert addAction:[UIAlertAction actionWithTitle:@"打开系统登录页" style:UIAlertActionStyleDefault
                handler:^(UIAlertAction *action) {
                    UIPasteboard.generalPasteboard.string = userCode;
                    NSURL *url = verification.length > 0 ? [NSURL URLWithString:verification] : nil;
                    [alert dismissViewControllerAnimated:YES completion:^{
                        if (url != nil) {
                            SFSafariViewController *safari = [[SFSafariViewController alloc] initWithURL:url];
                            weakSelf.authSafari = safari;
                            [presenter presentViewController:safari animated:YES completion:nil];
                        }
                        [weakSelf pollWithClientId:clientId
                                        deviceCode:deviceCode
                                          interval:MAX(interval, 5)
                                         presenter:presenter
                                        completion:completion];
                    }];
                }]];
            [alert addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
            [presenter presentViewController:alert animated:YES completion:nil];
        });
    }];
}

- (void)pollWithClientId:(NSString *)clientId
              deviceCode:(NSString *)deviceCode
                interval:(NSInteger)interval
               presenter:(UIViewController *)presenter
              completion:(NCLRAuthCompletion)completion {
    __weak typeof(self) weakSelf = self;
    NSString *body = [NSString stringWithFormat:
        @"grant_type=urn:ietf:params:oauth:grant-type:device_code&client_id=%@&device_code=%@",
        clientId, deviceCode];
    [self postForm:@"https://login.microsoftonline.com/consumers/oauth2/v2.0/token"
             body:body
       completion:^(NSDictionary *json, NSString *error) {
        if (error) {
            dispatch_async(dispatch_get_main_queue(), ^{ completion(nil, nil, error); });
            return;
        }
        NSString *accessToken = NCLRString(json[@"access_token"]);
        if (accessToken.length > 0) {
            [weakSelf exchangeMicrosoftToken:accessToken completion:completion];
            return;
        }
        NSString *code = NCLRString(json[@"error"]);
        if ([code isEqualToString:@"authorization_pending"]) {
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)interval * NSEC_PER_SEC),
                           dispatch_get_main_queue(), ^{
                [weakSelf pollWithClientId:clientId deviceCode:deviceCode
                                  interval:interval presenter:presenter completion:completion];
            });
            return;
        }
        if ([code isEqualToString:@"slow_down"]) {
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(interval + 5) * NSEC_PER_SEC),
                           dispatch_get_main_queue(), ^{
                [weakSelf pollWithClientId:clientId deviceCode:deviceCode
                                  interval:interval + 5 presenter:presenter completion:completion];
            });
            return;
        }
        NSString *message = NCLRString(json[@"error_description"]) ?: code ?: @"登录未完成";
        dispatch_async(dispatch_get_main_queue(), ^{ completion(nil, nil, message); });
    }];
}

- (void)exchangeMicrosoftToken:(NSString *)microsoftToken completion:(NCLRAuthCompletion)completion {
    NSDictionary *xblBody = @{
        @"Properties" : @{
            @"AuthMethod" : @"RPS",
            @"SiteName" : @"user.auth.xboxlive.com",
            @"RpsTicket" : [NSString stringWithFormat:@"d=%@", microsoftToken],
        },
        @"RelyingParty" : @"http://auth.xboxlive.com",
        @"TokenType" : @"JWT",
    };
    __weak typeof(self) weakSelf = self;
    [self reportProgress:0.55 status:@"正在验证 Xbox Live…"];
    [self postJSON:@"https://user.auth.xboxlive.com/user/authenticate"
              body:xblBody headers:@{} completion:^(NSDictionary *xbl, NSInteger status, NSString *error) {
        NSString *xblToken = NCLRString(xbl[@"Token"]);
        NSArray *xui = xbl[@"DisplayClaims"][@"xui"];
        NSString *uhs = xui.count > 0 ? NCLRString(xui.firstObject[@"uhs"]) : nil;
        if (error || xblToken.length == 0 || uhs.length == 0) {
            dispatch_async(dispatch_get_main_queue(), ^{
                completion(nil, nil, error ?: @"Xbox Live 认证失败");
            });
            return;
        }
        NSDictionary *xstsBody = @{
            @"Properties" : @{@"SandboxId" : @"RETAIL", @"UserTokens" : @[xblToken]},
            @"RelyingParty" : @"rp://api.minecraftservices.com/",
            @"TokenType" : @"JWT",
        };
        [weakSelf reportProgress:0.7 status:@"正在验证 XSTS…"];
        [weakSelf postJSON:@"https://xsts.auth.xboxlive.com/xsts/authorize"
                      body:xstsBody headers:@{} completion:^(NSDictionary *xsts, NSInteger xstsStatus, NSString *xstsError) {
            NSString *xstsToken = NCLRString(xsts[@"Token"]);
            if (xstsError || xstsToken.length == 0) {
                NSString *message = xstsError ?: NCLRString(xsts[@"Message"]) ?:
                    @"XSTS 认证失败（账号可能没有 Minecraft: Java Edition）";
                dispatch_async(dispatch_get_main_queue(), ^{ completion(nil, nil, message); });
                return;
            }
            NSDictionary *mcBody = @{
                @"identityToken" : [NSString stringWithFormat:@"XBL3.0 x=%@;%@", uhs, xstsToken],
            };
            [weakSelf reportProgress:0.85 status:@"正在登录 Minecraft…"];
            [weakSelf postJSON:@"https://api.minecraftservices.com/authentication/login_with_xbox"
                          body:mcBody headers:@{} completion:^(NSDictionary *mc, NSInteger mcStatus, NSString *mcError) {
                NSString *mcToken = NCLRString(mc[@"access_token"]);
                if (mcError || mcToken.length == 0) {
                    dispatch_async(dispatch_get_main_queue(), ^{
                        completion(nil, nil, mcError ?: @"无法换取 Minecraft token");
                    });
                    return;
                }
                [weakSelf fetchProfileWithToken:mcToken completion:completion];
            }];
        }];
    }];
}

- (void)refreshAppearance:(void (^)(NSDictionary *))completion {
    NSString *uuid = self.uuid;
    NSString *token = self.token;
    if (!uuid.length || !token.length || NCLRTokenExpired(token)) return;
    NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:
        [NSURL URLWithString:@"https://api.minecraftservices.com/minecraft/profile"]];
    request.timeoutInterval = 10.0;
    [request setValue:[@"Bearer " stringByAppendingString:token] forHTTPHeaderField:@"Authorization"];
    [[NSURLSession.sharedSession dataTaskWithRequest:request
        completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
        id profile = !error && [(NSHTTPURLResponse *)response statusCode] == 200 && data
            ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (![self.uuid isEqualToString:uuid] || ![self.token isEqualToString:token]) return;
            if (![profile isKindOfClass:NSDictionary.class] || ![profile[@"id"] isEqualToString:uuid]) return;
            NCLRSaveAppearance(profile);
            completion(profile);
        });
    }] resume];
}

- (void)uploadSkinData:(NSData *)png
               variant:(NSString *)variant
            completion:(void (^)(NSString *))completion {
    if (png.length == 0) {
        completion(@"皮肤文件为空");
        return;
    }
    if (self.token.length == 0) {
        completion(@"请先登录 Microsoft 正版账号");
        return;
    }
    NSString *boundary = [NSString stringWithFormat:@"NCLR-%@", NSUUID.UUID.UUIDString];
    NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:
        [NSURL URLWithString:@"https://api.minecraftservices.com/minecraft/profile/skins"]];
    request.HTTPMethod = @"POST";
    request.timeoutInterval = 25.0;
    [request setValue:[@"Bearer " stringByAppendingString:self.token] forHTTPHeaderField:@"Authorization"];
    [request setValue:[@"multipart/form-data; boundary=" stringByAppendingString:boundary]
   forHTTPHeaderField:@"Content-Type"];
    request.HTTPBody = NCLRSkinMultipartBody(boundary, variant ?: @"classic", png);
    [[NSURLSession.sharedSession dataTaskWithRequest:request
        completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
        NSInteger status = [(NSHTTPURLResponse *)response statusCode];
        NSDictionary *json = data.length
            ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (error) {
                completion(error.localizedDescription ?: @"无法连接 Minecraft 皮肤服务");
                return;
            }
            if (status == 200 || status == 204) {
                completion(nil);
                return;
            }
            NSString *message = [json isKindOfClass:NSDictionary.class]
                ? (NCLRString(json[@"errorMessage"]) ?: NCLRString(json[@"path"])) : nil;
            completion(message.length ? message
                : [NSString stringWithFormat:@"同步失败（HTTP %ld）", (long)status]);
        });
    }] resume];
}

- (void)fetchProfileWithToken:(NSString *)token completion:(NCLRAuthCompletion)completion {
    [self reportProgress:0.95 status:@"正在读取玩家档案…"];
    __weak typeof(self) weakSelf = self;
    NSMutableURLRequest *request = [NSMutableURLRequest
        requestWithURL:[NSURL URLWithString:@"https://api.minecraftservices.com/minecraft/profile"]];
    [request setValue:[NSString stringWithFormat:@"Bearer %@", token]
   forHTTPHeaderField:@"Authorization"];
    [[NSURLSession.sharedSession dataTaskWithRequest:request
        completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
            NSInteger status = [(NSHTTPURLResponse *)response statusCode];
            id profile = data.length ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
            NSString *name = [profile isKindOfClass:NSDictionary.class] ? NCLRString(profile[@"name"]) : nil;
            NSString *uuid = [profile isKindOfClass:NSDictionary.class] ? NCLRString(profile[@"id"]) : nil;
            dispatch_async(dispatch_get_main_queue(), ^{
                NCLRAuth *auth = weakSelf;
                if (error || status != 200 || !NCLRAvatarURLForName(name) || uuid.length != 32) {
                    [auth.authSafari dismissViewControllerAnimated:YES completion:nil];
                    auth.authSafari = nil;
                    completion(nil, nil, error.localizedDescription ?: @"无法读取 Minecraft 正版玩家资料");
                    return;
                }
                NCLRSaveAppearance(profile);
                auth.token = token;
                auth.name = name;
                auth.uuid = uuid;
                auth.avatarURL = NCLRAvatarURLForName(name);
                NCLRKeychainWrite(token);
                NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
                [defaults setObject:name forKey:kNCLRAccountNameKey];
                [defaults setObject:uuid forKey:kNCLRAccountUUIDKey];
                [[NSNotificationCenter defaultCenter] postNotificationName:NCLRAvatarUpdatedNotification object:auth];
                [weakSelf.authSafari dismissViewControllerAnimated:YES completion:nil];
                weakSelf.authSafari = nil;
                [auth reportProgress:1.0 status:@"登录完成"];
                completion(token, name, nil);
            });
        }] resume];
}
@end

#pragma mark - UI helpers

@interface NCLRPageController : UIViewController
@property (nonatomic, strong) UIScrollView *scroll;
@property (nonatomic, strong) UIStackView *stack;
@property (nonatomic, strong) NSLayoutConstraint *stackLeading;
@property (nonatomic, strong) NSLayoutConstraint *stackTrailing;
@property (nonatomic, copy) void (^onDataChanged)(void);
- (void)setupPage;
- (UILabel *)label:(NSString *)text size:(CGFloat)size weight:(UIFontWeight)weight color:(UIColor *)color;
- (UIView *)card;
- (UIButton *)button:(NSString *)title action:(SEL)action primary:(BOOL)primary;
- (UILabel *)eyebrow:(NSString *)text;
- (UIView *)headerWithTitle:(NSString *)title
                   subtitle:(NSString *)subtitle
                actionTitle:(NSString *)actionTitle
                     action:(SEL)action;
- (UIView *)rowWithTitle:(NSString *)title detail:(NSString *)detail;
@end

@implementation NCLRPageController
- (void)setupPage {
    self.view.backgroundColor = UIColor.clearColor;
    self.scroll = [[UIScrollView alloc] init];
    self.scroll.translatesAutoresizingMaskIntoConstraints = NO;
    self.scroll.alwaysBounceVertical = YES;
    self.scroll.showsVerticalScrollIndicator = NO;
    [self.view addSubview:self.scroll];
    self.stack = [[UIStackView alloc] init];
    self.stack.axis = UILayoutConstraintAxisVertical;
    self.stack.spacing = 14.0;
    self.stack.translatesAutoresizingMaskIntoConstraints = NO;
    [self.scroll addSubview:self.stack];
    self.stackLeading = [self.stack.leadingAnchor constraintEqualToAnchor:self.scroll.frameLayoutGuide.leadingAnchor constant:24.0];
    self.stackTrailing = [self.stack.trailingAnchor constraintEqualToAnchor:self.scroll.frameLayoutGuide.trailingAnchor constant:-24.0];
    [NSLayoutConstraint activateConstraints:@[
        [self.scroll.leadingAnchor constraintEqualToAnchor:self.view.leadingAnchor],
        [self.scroll.trailingAnchor constraintEqualToAnchor:self.view.trailingAnchor],
        [self.scroll.topAnchor constraintEqualToAnchor:self.view.topAnchor],
        [self.scroll.bottomAnchor constraintEqualToAnchor:self.view.bottomAnchor],
        self.stackLeading,
        self.stackTrailing,
        [self.stack.topAnchor constraintEqualToAnchor:self.scroll.contentLayoutGuide.topAnchor constant:18.0],
        [self.stack.bottomAnchor constraintEqualToAnchor:self.scroll.contentLayoutGuide.bottomAnchor constant:-24.0],
    ]];
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    CGFloat width = self.view.bounds.size.width;
    CGFloat pad = width < 560.0 ? 14.0 : (width < 760.0 ? 18.0 : 24.0);
    self.stackLeading.constant = pad;
    self.stackTrailing.constant = -pad;
    UIEdgeInsets inset = self.scroll.contentInset;
    CGFloat originalBottomInset = MAX(16.0, self.view.safeAreaInsets.bottom + 12.0);
    inset.bottom = originalBottomInset / 3.0;
    self.scroll.contentInset = inset;
    self.scroll.verticalScrollIndicatorInsets = inset;
}

- (UILabel *)label:(NSString *)text size:(CGFloat)size weight:(UIFontWeight)weight color:(UIColor *)color {
    UILabel *label = [[UILabel alloc] init];
    label.text = text;
    label.textColor = color;
    label.font = [UIFont systemFontOfSize:size weight:weight];
    label.numberOfLines = 0;
    label.translatesAutoresizingMaskIntoConstraints = NO;
    return label;
}

- (UILabel *)eyebrow:(NSString *)text {
    UILabel *label = [self label:text size:9.0 weight:UIFontWeightBold
                            color:NCLRColor(0.50, 0.50, 0.50, 1.0)];
    label.attributedText = [[NSAttributedString alloc] initWithString:text attributes:@{
        NSKernAttributeName : @1.6
    }];
    return label;
}

- (UIView *)card {
    UIView *card = [[UIView alloc] init];
    card.translatesAutoresizingMaskIntoConstraints = NO;
    card.backgroundColor = NCLRSurface();
    card.layer.cornerRadius = 18.0;
    card.clipsToBounds = YES;
    return card;
}

- (UIButton *)button:(NSString *)title action:(SEL)action primary:(BOOL)primary {
    UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
    [button setTitle:title forState:UIControlStateNormal];
    button.titleLabel.font = [UIFont systemFontOfSize:15.0 weight:UIFontWeightSemibold];
    button.layer.cornerRadius = 12.0;
    button.translatesAutoresizingMaskIntoConstraints = NO;
    [button.heightAnchor constraintGreaterThanOrEqualToConstant:42.0].active = YES;
    if (primary) {
        [button setTitleColor:NCLRDarkMode ? UIColor.blackColor : UIColor.whiteColor forState:UIControlStateNormal];
        button.backgroundColor = NCLRAccent();
        [button setTitleColor:NCLRDarkMode ? UIColor.blackColor : UIColor.whiteColor forState:UIControlStateDisabled];
    } else {
        [button setTitleColor:NCLRColor(0.94, 0.94, 0.94, 1.0) forState:UIControlStateNormal];
        button.backgroundColor = NCLRRaisedSurface();
    }
    [button addTarget:self action:action forControlEvents:UIControlEventTouchUpInside];
    return button;
}

- (UIView *)headerWithTitle:(NSString *)title
                   subtitle:(NSString *)subtitle
                actionTitle:(NSString *)actionTitle
                     action:(SEL)action {
    UIView *header = [[UIView alloc] init];
    header.translatesAutoresizingMaskIntoConstraints = NO;
    UILabel *titleLabel = [self label:title size:28.0 weight:UIFontWeightBold
                                color:NCLRColor(1.0, 1.0, 1.0, 1.0)];
    UILabel *subtitleLabel = [self label:subtitle size:11.0 weight:UIFontWeightRegular
                                   color:NCLRColor(0.62, 0.62, 0.62, 1.0)];
    [header addSubview:titleLabel];
    [header addSubview:subtitleLabel];
    [NSLayoutConstraint activateConstraints:@[
        [titleLabel.leadingAnchor constraintEqualToAnchor:header.leadingAnchor],
        [titleLabel.topAnchor constraintEqualToAnchor:header.topAnchor],
        [subtitleLabel.leadingAnchor constraintEqualToAnchor:titleLabel.leadingAnchor],
        [subtitleLabel.topAnchor constraintEqualToAnchor:titleLabel.bottomAnchor constant:4.0],
        [subtitleLabel.bottomAnchor constraintEqualToAnchor:header.bottomAnchor],
    ]];
    if (actionTitle.length > 0) {
        UIButton *button = [self button:actionTitle action:action primary:NO];
        [header addSubview:button];
        [NSLayoutConstraint activateConstraints:@[
            [button.trailingAnchor constraintEqualToAnchor:header.trailingAnchor],
            [button.centerYAnchor constraintEqualToAnchor:titleLabel.centerYAnchor],
            [button.widthAnchor constraintGreaterThanOrEqualToConstant:100.0],
        ]];
        [titleLabel.trailingAnchor constraintLessThanOrEqualToAnchor:button.leadingAnchor constant:-12.0].active = YES;
    } else {
        [titleLabel.trailingAnchor constraintLessThanOrEqualToAnchor:header.trailingAnchor].active = YES;
    }
    return header;
}

- (UIView *)rowWithTitle:(NSString *)title detail:(NSString *)detail {
    UIView *row = [[UIView alloc] init];
    row.translatesAutoresizingMaskIntoConstraints = NO;
    UILabel *titleLabel = [self label:title size:14.0 weight:UIFontWeightSemibold
                                color:NCLRColor(0.96, 0.96, 0.96, 1.0)];
    UILabel *detailLabel = [self label:detail size:11.0 weight:UIFontWeightRegular
                                 color:NCLRColor(0.62, 0.62, 0.62, 1.0)];
    [row addSubview:titleLabel];
    [row addSubview:detailLabel];
    [NSLayoutConstraint activateConstraints:@[
        [titleLabel.leadingAnchor constraintEqualToAnchor:row.leadingAnchor],
        [titleLabel.topAnchor constraintEqualToAnchor:row.topAnchor],
        [titleLabel.trailingAnchor constraintLessThanOrEqualToAnchor:row.trailingAnchor],
        [detailLabel.leadingAnchor constraintEqualToAnchor:titleLabel.leadingAnchor],
        [detailLabel.topAnchor constraintEqualToAnchor:titleLabel.bottomAnchor constant:3.0],
        [detailLabel.trailingAnchor constraintLessThanOrEqualToAnchor:row.trailingAnchor],
        [detailLabel.bottomAnchor constraintEqualToAnchor:row.bottomAnchor],
    ]];
    return row;
}
@end

#pragma mark - Pages

// A small, unlit voxel scene. Each face samples the account's original texture.
@interface NCLRPlayerStage : SCNView
- (void)showSkin:(UIImage *)skin cape:(UIImage *)cape slim:(BOOL)slim;
@end

static NSArray<SCNMaterial *> *NCLRPlayerMaterials(UIImage *atlas, NSInteger u, NSInteger v,
                                                     NSInteger w, NSInteger h, NSInteger d,
                                                     CGFloat atlasHeight, UIColor *fallback) {
    CGRect faces[] = {
        CGRectMake(u + d, v + d, w, h), CGRectMake(u + d + w, v + d, d, h),
        CGRectMake(u + 2*d + w, v + d, w, h), CGRectMake(u, v + d, d, h),
        CGRectMake(u + d, v, w, d), CGRectMake(u + d + w, v, w, d),
    };
    NSMutableArray *materials = [NSMutableArray arrayWithCapacity:6];
    for (NSUInteger i = 0; i < 6; i++) {
        SCNMaterial *material = [SCNMaterial material];
        material.lightingModelName = SCNLightingModelConstant;
        material.diffuse.magnificationFilter = SCNFilterModeNearest;
        material.diffuse.minificationFilter = SCNFilterModeNearest;
        material.diffuse.contents = fallback;
        CGImageRef image = atlas.CGImage;
        if (image) {
            CGFloat sx = CGImageGetWidth(image) / 64.0;
            CGFloat sy = CGImageGetHeight(image) / atlasHeight;
            CGRect face = faces[i];
            CGRect pixels = CGRectMake(face.origin.x * sx, face.origin.y * sy, face.size.width * sx, face.size.height * sy);
            CGImageRef crop = CGImageCreateWithImageInRect(image, pixels);
            if (crop) {
                material.diffuse.contents = [UIImage imageWithCGImage:crop];
                CGImageRelease(crop);
            }
        }
        [materials addObject:material];
    }
    return materials;
}

@implementation NCLRPlayerStage {
    SCNNode *_model;
    CGFloat _yaw;
}
- (instancetype)initWithFrame:(CGRect)frame {
    self = [super initWithFrame:frame options:nil];
    if (!self) return nil;
    self.scene = [SCNScene scene];
    self.backgroundColor = UIColor.clearColor;
    self.opaque = NO;
    self.antialiasingMode = SCNAntialiasingModeMultisampling2X;
    self.preferredFramesPerSecond = 30;
    self.accessibilityLabel = @"玩家模型，可拖动旋转";
    self.isAccessibilityElement = YES;
    SCNNode *camera = [SCNNode node];
    camera.camera = [SCNCamera camera];
    camera.camera.usesOrthographicProjection = YES;
    camera.camera.orthographicScale = 21;
    camera.position = SCNVector3Make(0, 6, 50);
    camera.eulerAngles = SCNVector3Make(-0.12, 0, 0);
    [self.scene.rootNode addChildNode:camera];
    self.pointOfView = camera;
    _yaw = -0.55;
    [self addGestureRecognizer:[[UIPanGestureRecognizer alloc] initWithTarget:self action:@selector(rotatePlayer:)]];
    [self showSkin:nil cape:nil slim:NO];
    return self;
}

- (void)didMoveToWindow {
    [super didMoveToWindow];
    self.playing = self.window != nil && !UIAccessibilityIsReduceMotionEnabled();
}

- (void)rotatePlayer:(UIPanGestureRecognizer *)gesture {
    _yaw += [gesture translationInView:self].x * 0.018;
    _model.eulerAngles = SCNVector3Make(0, _yaw, 0);
    [gesture setTranslation:CGPointZero inView:self];
}

- (SCNNode *)boxWithAtlas:(UIImage *)atlas uv:(CGPoint)uv size:(SCNVector3)size
                 position:(SCNVector3)position atlasHeight:(CGFloat)atlasHeight color:(UIColor *)color {
    SCNBox *box = [SCNBox boxWithWidth:size.x height:size.y length:size.z chamferRadius:0];
    box.materials = NCLRPlayerMaterials(atlas, uv.x, uv.y, size.x, size.y, size.z, atlasHeight, color);
    SCNNode *part = [SCNNode nodeWithGeometry:box];
    part.position = position;
    [_model addChildNode:part];
    return part;
}

- (void)showSkin:(UIImage *)skin cape:(UIImage *)cape slim:(BOOL)slim {
    [_model removeFromParentNode];
    _model = [SCNNode node];
    [self.scene.rootNode addChildNode:_model];
    _model.eulerAngles = SCNVector3Make(0, _yaw, 0);
    BOOL legacy = skin && CGImageGetWidth(skin.CGImage) == 2 * CGImageGetHeight(skin.CGImage);
    CGFloat height = legacy ? 32 : 64;
    CGFloat arm = slim ? 3 : 4;
    UIColor *face = [UIColor colorWithRed:0.80 green:0.58 blue:0.44 alpha:1];
    UIColor *shirt = NCLRAccent();
    UIColor *trousers = [UIColor colorWithRed:0.19 green:0.28 blue:0.40 alpha:1];
    [self boxWithAtlas:skin uv:CGPointMake(0,0) size:SCNVector3Make(8,8,8)
              position:SCNVector3Make(0,12,0) atlasHeight:height color:face];
    [self boxWithAtlas:skin uv:CGPointMake(16,16) size:SCNVector3Make(8,12,4)
              position:SCNVector3Make(0,2,0) atlasHeight:height color:shirt];
    [self boxWithAtlas:skin uv:CGPointMake(40,16) size:SCNVector3Make(arm,12,4)
              position:SCNVector3Make(-4-arm/2,2,0) atlasHeight:height color:shirt];
    [self boxWithAtlas:skin uv:legacy ? CGPointMake(40,16) : CGPointMake(32,48) size:SCNVector3Make(arm,12,4)
              position:SCNVector3Make(4+arm/2,2,0) atlasHeight:height color:shirt];
    [self boxWithAtlas:skin uv:CGPointMake(0,16) size:SCNVector3Make(4,12,4)
              position:SCNVector3Make(-2,-10,0) atlasHeight:height color:trousers];
    [self boxWithAtlas:skin uv:legacy ? CGPointMake(0,16) : CGPointMake(16,48) size:SCNVector3Make(4,12,4)
              position:SCNVector3Make(2,-10,0) atlasHeight:height color:trousers];
    if (skin) {
        SCNNode *hat = [self boxWithAtlas:skin uv:CGPointMake(32,0) size:SCNVector3Make(8,8,8)
              position:SCNVector3Make(0,12,0) atlasHeight:height color:UIColor.clearColor];
        hat.scale = SCNVector3Make(1.10,1.10,1.10);
    }
    if (cape) {
        SCNNode *cloth = [self boxWithAtlas:cape uv:CGPointZero size:SCNVector3Make(10,16,1)
              position:SCNVector3Make(0,-0.4,-3.0) atlasHeight:32 color:NCLRAccent()];
        cloth.eulerAngles = SCNVector3Make(0.14,0,0);
    }
    if (!UIAccessibilityIsReduceMotionEnabled()) {
        SCNAction *up = [SCNAction moveByX:0 y:0.45 z:0 duration:1.6];
        up.timingMode = SCNActionTimingModeEaseInEaseOut;
        [_model runAction:[SCNAction repeatActionForever:[SCNAction sequence:@[up, up.reversedAction]]]];
    }
}
@end

@interface NCLRHomeController : NCLRPageController
@property (nonatomic, strong) UILabel *prepareStatusLabel;
@property (nonatomic, strong) UIButton *launchButton;
@property (nonatomic, strong) UIButton *cancelLaunchDownload;
@property (nonatomic, strong) UIProgressView *launchProgress;
@property (nonatomic) BOOL checkingAccount;
@end

@implementation NCLRHomeController
- (void)loadStage:(NCLRPlayerStage *)stage appearance:(NSDictionary *)profile {
    NSDictionary *skin = NCLRActiveTexture(profile, @"skins");
    NSDictionary *cape = NCLRActiveTexture(profile, @"capes");
    BOOL slim = [NCLRString(skin[@"variant"]).lowercaseString isEqualToString:@"slim"];
    __block UIImage *skinImage = nil;
    __block UIImage *capeImage = nil;
    dispatch_group_t textures = dispatch_group_create();
    dispatch_group_enter(textures);
    NCLRFetchTexture(skin, ^(UIImage *image) { skinImage = image; dispatch_group_leave(textures); });
    dispatch_group_enter(textures);
    NCLRFetchTexture(cape, ^(UIImage *image) { capeImage = image; dispatch_group_leave(textures); });
    dispatch_group_notify(textures, dispatch_get_main_queue(), ^{
        if (![NCLRAuth.shared.uuid isEqualToString:profile[@"id"]]) return;
        NSString *uuid = profile[@"id"];
        NSString *skinPath = NCLRTextureCache(uuid, @"skin.png");
        NSString *capePath = NCLRTextureCache(uuid, @"cape.png");
        if (skinPath && skinImage) [UIImagePNGRepresentation(skinImage) writeToFile:skinPath atomically:YES];
        if (capePath && capeImage) [UIImagePNGRepresentation(capeImage) writeToFile:capePath atomically:YES];
        if (capePath && !cape) [NSFileManager.defaultManager removeItemAtPath:capePath error:nil];
        [stage showSkin:skinImage cape:capeImage slim:slim];
    });
}

- (void)viewDidLoad {
    [super viewDidLoad];
    [self setupPage];
    NCLRStore *store = NCLRStore.shared;
    NCLRVersion *selected = store.selected;

    UIView *hero = [self card];
    hero.backgroundColor = NCLRSunkenSurface();
    UILabel *heroEyebrow = [self eyebrow:@"NCLR · 游戏大厅"];
    heroEyebrow.textColor = NCLRAccent();
    NSString *heroTitleText = selected.name ?: @"Minecraft 26.3";
    UILabel *heroTitle = [self label:heroTitleText
                                size:28.0 weight:UIFontWeightBold
                               color:NCLRColor(1.0, 1.0, 1.0, 1.0)];
    NSString *gameText = selected.gameVersion ?: @"26.3";
    NSString *loaderText = selected.loader ?: @"Vanilla";
    NSString *stateText = selected.installed ? @"已安装" : @"配置文件";
    UILabel *heroDetail = [self label:[NSString stringWithFormat:@"%@ · %@ · %@",
        gameText, loaderText, stateText]
                                  size:11.0 weight:UIFontWeightRegular
                                 color:NCLRColor(0.64, 0.64, 0.64, 1.0)];
    UIButton *launch = [self button:@"启动游戏" action:@selector(launchTapped) primary:YES];
    launch.titleLabel.font = [UIFont systemFontOfSize:17.0 weight:UIFontWeightBold];
    [launch.heightAnchor constraintEqualToConstant:50.0].active = YES;
    self.launchButton = launch;
    self.launchProgress = [[UIProgressView alloc] initWithProgressViewStyle:UIProgressViewStyleDefault];
    self.launchProgress.progressTintColor = NCLRAccent();
    self.launchProgress.trackTintColor = NCLRRaisedSurface();
    self.cancelLaunchDownload = [self button:@"取消下载" action:@selector(cancelLaunchPreparation) primary:NO];
    UILabel *hint = [self label:NCLRResourcePreparer.shared.lastLine ?: @""
                           size:12.0 weight:UIFontWeightMedium
                          color:NCLRColor(0.65, 0.65, 0.65, 1.0)];
    self.prepareStatusLabel = hint;
    hint.hidden = hint.text.length == 0;
    UIStackView *heroStack = [[UIStackView alloc] initWithArrangedSubviews:
        @[heroEyebrow, heroTitle, heroDetail, launch, self.launchProgress, hint, self.cancelLaunchDownload]];
    heroStack.axis = UILayoutConstraintAxisVertical;
    heroStack.spacing = 8.0;
    heroStack.translatesAutoresizingMaskIntoConstraints = NO;
    UIView *stagePanel = [UIView new];
    stagePanel.translatesAutoresizingMaskIntoConstraints = NO;
    stagePanel.backgroundColor = NCLRCanvas();
    stagePanel.layer.cornerRadius = 16;
    stagePanel.clipsToBounds = YES;
    UIImageSymbolConfiguration *symbolStyle = [UIImageSymbolConfiguration configurationWithPointSize:108
                                                                                          weight:UIImageSymbolWeightUltraLight];
    UIImageView *orbit = [[UIImageView alloc] initWithImage:[UIImage systemImageNamed:@"circle.dotted"
                                                                   withConfiguration:symbolStyle]];
    orbit.translatesAutoresizingMaskIntoConstraints = NO;
    orbit.tintColor = [NCLRAccent() colorWithAlphaComponent:0.26];
    orbit.contentMode = UIViewContentModeScaleAspectFit;
    [stagePanel addSubview:orbit];
    NCLRPlayerStage *stage = [[NCLRPlayerStage alloc] initWithFrame:CGRectZero];
    stage.translatesAutoresizingMaskIntoConstraints = NO;
    [stagePanel addSubview:stage];
    NCLRAuth *auth = NCLRAuth.shared;
    UILabel *player = [self label:auth.name ?: @"访客" size:13 weight:UIFontWeightSemibold
                             color:NCLRColor(0.94,0.94,0.94,1)];
    player.textAlignment = NSTextAlignmentCenter;
    [stagePanel addSubview:player];
    [hero addSubview:stagePanel];
    [hero addSubview:heroStack];
    [NSLayoutConstraint activateConstraints:@[
        [heroStack.leadingAnchor constraintEqualToAnchor:hero.leadingAnchor constant:20],
        [heroStack.centerYAnchor constraintEqualToAnchor:hero.centerYAnchor],
        [heroStack.topAnchor constraintGreaterThanOrEqualToAnchor:hero.topAnchor constant:18],
        [heroStack.bottomAnchor constraintLessThanOrEqualToAnchor:hero.bottomAnchor constant:-18],
        [stagePanel.leadingAnchor constraintEqualToAnchor:heroStack.trailingAnchor constant:14],
        [stagePanel.trailingAnchor constraintEqualToAnchor:hero.trailingAnchor constant:-12],
        [stagePanel.topAnchor constraintEqualToAnchor:hero.topAnchor constant:12],
        [stagePanel.bottomAnchor constraintEqualToAnchor:hero.bottomAnchor constant:-12],
        [stagePanel.widthAnchor constraintEqualToAnchor:hero.widthAnchor multiplier:0.41],
        [stagePanel.heightAnchor constraintGreaterThanOrEqualToConstant:204],
        [orbit.centerXAnchor constraintEqualToAnchor:stagePanel.centerXAnchor],
        [orbit.centerYAnchor constraintEqualToAnchor:stagePanel.centerYAnchor constant:-6],
        [orbit.widthAnchor constraintEqualToAnchor:stagePanel.widthAnchor multiplier:0.76],
        [orbit.heightAnchor constraintEqualToAnchor:orbit.widthAnchor],
        [stage.leadingAnchor constraintEqualToAnchor:stagePanel.leadingAnchor],
        [stage.trailingAnchor constraintEqualToAnchor:stagePanel.trailingAnchor],
        [stage.topAnchor constraintEqualToAnchor:stagePanel.topAnchor],
        [stage.bottomAnchor constraintEqualToAnchor:player.topAnchor],
        [player.leadingAnchor constraintEqualToAnchor:stagePanel.leadingAnchor constant:8],
        [player.trailingAnchor constraintEqualToAnchor:stagePanel.trailingAnchor constant:-8],
        [player.bottomAnchor constraintEqualToAnchor:stagePanel.bottomAnchor constant:-10],
    ]];
    NSDictionary *cached = NCLRReadAppearance(auth.uuid);
    if (cached) [self loadStage:stage appearance:cached];
    __weak typeof(self) weakSelf = self;
    __weak NCLRPlayerStage *weakStage = stage;
    [auth refreshAppearance:^(NSDictionary *appearance) {
        if (![appearance isEqualToDictionary:cached] && weakStage) {
            [weakSelf loadStage:weakStage appearance:appearance];
        }
    }];
    [self.stack addArrangedSubview:hero];

    UIStackView *stats = [[UIStackView alloc] init];
    stats.axis = UILayoutConstraintAxisHorizontal;
    stats.spacing = 10.0;
    stats.distribution = UIStackViewDistributionFillEqually;
    NSArray *statTitles = @[@"版本", @"模组", @"账号"];
    BOOL premium = NCLRAuth.shared.token.length > 0;
    NSString *accountText = premium
        ? (NCLRAuth.shared.name ?: @"正版用户")
        : @"未登录";
    NSArray *statValues = @[
        [NSString stringWithFormat:@"%lu", (unsigned long)store.versions.count],
        [NSString stringWithFormat:@"%lu", (unsigned long)store.mods.count],
        accountText,
    ];
    for (NSInteger i = 0; i < statTitles.count; i++) {
        UIView *card = [self card];
        UILabel *title = [self eyebrow:statTitles[i]];
        UILabel *value = [self label:statValues[i] size:20.0 weight:UIFontWeightBold
                               color:NCLRColor(1.0, 1.0, 1.0, 1.0)];
        UIStackView *stack = [[UIStackView alloc] initWithArrangedSubviews:@[title, value]];
        stack.axis = UILayoutConstraintAxisVertical;
        stack.spacing = 5.0;
        stack.translatesAutoresizingMaskIntoConstraints = NO;
        [card addSubview:stack];
        [NSLayoutConstraint activateConstraints:@[
            [stack.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:14.0],
            [stack.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-14.0],
            [stack.topAnchor constraintEqualToAnchor:card.topAnchor constant:12.0],
            [stack.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-12.0],
        ]];
        [stats addArrangedSubview:card];
    }
    [self.stack addArrangedSubview:stats];

    [self.stack addArrangedSubview:[self eyebrow:@"版本库"]];
    for (NCLRVersion *version in store.versions) {
        UIView *card = [self card];
        UIView *row = [self rowWithTitle:version.name
                                 detail:[NSString stringWithFormat:@"%@ · %@",
                                    version.gameVersion, version.loader]];
        NSString *badgeTitle = [version.identifier isEqualToString:store.selectedVersion]
            ? @"当前" : (version.installed ? @"已安装" : @"配置");
        UIColor *badgeColor = [version.identifier isEqualToString:store.selectedVersion]
            ? NCLRColor(0.95, 0.95, 0.95, 1.0)
            : NCLRColor(0.58, 0.58, 0.58, 1.0);
        UILabel *badge = [self label:badgeTitle
                                size:10.0 weight:UIFontWeightSemibold
                               color:badgeColor];
        [card addSubview:row];
        [card addSubview:badge];
        [NSLayoutConstraint activateConstraints:@[
            [row.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:16.0],
            [row.topAnchor constraintEqualToAnchor:card.topAnchor constant:12.0],
            [row.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-12.0],
            [row.trailingAnchor constraintLessThanOrEqualToAnchor:badge.leadingAnchor constant:-12.0],
            [badge.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-16.0],
            [badge.centerYAnchor constraintEqualToAnchor:card.centerYAnchor],
        ]];
        [self.stack addArrangedSubview:card];
    }

    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(prepareProgress:) name:NCLRPrepareProgressNotification object:nil];
    [center addObserver:self selector:@selector(prepareFinished:) name:NCLRPrepareFinishedNotification object:nil];
    [self updateLaunchControlsAnimated:NO];
}

- (void)updateLaunchControlsAnimated:(BOOL)animated {
    NCLRResourcePreparer *preparer = NCLRResourcePreparer.shared;
    BOOL preparing = preparer.preparing;
    NSString *title = self.checkingAccount ? @"正在验证账号…" : @"启动游戏";
    if (preparing) {
        title = preparer.cancelRequested ? @"正在取消…"
            : preparer.cancellable ? @"正在下载游戏资源…" : @"正在组装游戏资源…";
    }
    [self.launchButton setTitle:title forState:UIControlStateNormal];
    self.launchButton.enabled = !preparing && !self.checkingAccount;
    BOOL showProgress = preparing && !preparer.cancelRequested;
    BOOL showCancel = showProgress && preparer.cancellable;
    BOOL changed = (self.launchProgress.hidden == showProgress ||
                    self.cancelLaunchDownload.hidden == showCancel ||
                    self.prepareStatusLabel.hidden == (self.prepareStatusLabel.text.length > 0));
    void (^layout)(void) = ^{
        self.launchProgress.hidden = !showProgress;
        self.cancelLaunchDownload.hidden = !showCancel;
        self.prepareStatusLabel.hidden = self.prepareStatusLabel.text.length == 0;
        [self.view layoutIfNeeded];
    };
    if (changed && animated && !UIAccessibilityIsReduceMotionEnabled()) {
        [UIView animateWithDuration:0.20 delay:0 options:UIViewAnimationOptionBeginFromCurrentState animations:layout completion:nil];
    } else if (changed) {
        layout();
    }
    [self.launchProgress setProgress:preparer.progressValue
                           animated:animated && !UIAccessibilityIsReduceMotionEnabled()];
}

- (void)cancelLaunchPreparation {
    [NCLRResourcePreparer.shared cancel];
    self.prepareStatusLabel.text = @"正在取消，已下载的资源会保留";
    [self updateLaunchControlsAnimated:YES];
}

- (void)showLaunchError:(NSString *)message {
    self.prepareStatusLabel.text = message;
    [self updateLaunchControlsAnimated:YES];
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"无法启动游戏" message:message
                                                           preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)writePerformanceOptions {
    NSString *path = [NCLRDocuments() stringByAppendingPathComponent:@"options.txt"];
    NSMutableArray<NSString *> *lines = [[[NSString stringWithContentsOfFile:path
                                                                  encoding:NSUTF8StringEncoding
                                                                     error:nil]
        componentsSeparatedByString:@"\n"] mutableCopy] ?: [NSMutableArray array];
    NSDictionary<NSString *, NSString *> *wanted = @{
        @"maxFps" : @"120",
        @"batteryMode" : @"false",
        @"enableVsync" : @"true",
    };
    for (NSString *key in wanted) {
        NSString *prefix = [key stringByAppendingString:@":"];
        NSInteger found = -1;
        for (NSInteger i = 0; i < (NSInteger)lines.count; i++) {
            if ([lines[i] hasPrefix:prefix]) {
                found = i;
                break;
            }
        }
        NSString *line = [prefix stringByAppendingString:wanted[key]];
        if (found >= 0) {
            lines[found] = line;
        } else {
            [lines addObject:line];
        }
    }
    [[lines componentsJoinedByString:@"\n"] writeToFile:path atomically:YES
                                                encoding:NSUTF8StringEncoding error:nil];
}

- (void)launchTapped {
    if (NCLRResourcePreparer.shared.preparing || self.checkingAccount) return;
    NCLRAuth *auth = NCLRAuth.shared;
    NSDictionary *offlineProfile = nil;
    if (auth.token.length == 0 || NCLRTokenExpired(auth.token)) {
        if (auth.token.length > 0) {
            [auth logout];
            [[NSNotificationCenter defaultCenter] postNotificationName:NCLRAvatarUpdatedNotification object:auth];
        }
        offlineProfile = NCLRActiveOfflineProfile();
        if (offlineProfile == nil) {
            [self showLaunchError:@"请在账号页登录 Microsoft 正版账号后启动游戏。"];
            return;
        }
        auth.offlineProfile = offlineProfile;
        auth.name = offlineProfile[@"name"];
        auth.uuid = offlineProfile[@"uuid"];
        auth.avatarURL = nil;
    } else {
        auth.offlineProfile = nil;
    }
    if (offlineProfile == nil && (auth.uuid.length == 0 || !NCLRAvatarURLForName(auth.name))) {
        self.checkingAccount = YES;
        [self updateLaunchControlsAnimated:YES];
        [auth fetchProfileWithToken:auth.token completion:^(NSString *token, NSString *name, NSString *error) {
            self.checkingAccount = NO;
            if (!self.viewIfLoaded.window) return;
            if (error) {
                [self showLaunchError:@"无法确认玩家资料。请检查网络，或退出账号后重新登录。"];
                return;
            }
            [self launchTapped];
        }];
        return;
    }

    [self importBundledModsIfAny];

    NSString *resources = [NCLRDocuments() stringByAppendingPathComponent:@"horizon-client/26.3"];
    NSFileManager *files = NSFileManager.defaultManager;
    NSArray<NSString *> *required = @[@"horizon-resources.json", @"assets/minecraft/sounds.json", @"assets/minecraft/sounds"];
    BOOL missing = NO;
    for (NSString *relative in required) {
        if (![files fileExistsAtPath:[resources stringByAppendingPathComponent:relative]]) {
            missing = YES;
            break;
        }
    }
    // A local build can carry the prepared tree; it is imported instead of exported.
    if (missing && [self importBundledResourcesIfAvailable]) {
        return;
    }
    if (missing) {
        [self prepareResources];
        return;
    }

    NSString *touchController = NCLRActiveTouchController();
    NSError *touchError = nil;
    BOOL touchReady = YES;
    if ([touchController isEqualToString:@"touchpad"]) {
        touchReady = [NCLRReadTouchpadProfile() prepareForGameWithError:&touchError];
    } else {
        touchReady = [NCLRKeymap.shared saveWithError:&touchError];
    }
    if (!touchReady) {
        [self showLaunchError:touchError.localizedDescription ?: @"无法保存触控布局。"];
        return;
    }
    [self writePerformanceOptions];
    NSString *game = NCLRDocuments();
    NCLRCreateDirectory(game);
    // The engine reads the wasm memory limit from horizon-mods.txt when it loads mods.
    NCLRWriteWasmMemoryCap(NCLRWasmMemoryMib());
    NSString *sessionPath = [game stringByAppendingPathComponent:@".nclr-session.json"];
    setenv("HORIZON_HOME", game.UTF8String, 1);
    setenv("HORIZON_IOS_TOUCH_CONTROLLER", touchController.UTF8String, 1);
    unsetenv("HORIZON_OFFLINE_SKIN");
    unsetenv("HORIZON_OFFLINE_CAPE");
    unsetenv("HORIZON_OFFLINE_SKIN_MODEL");
    if (offlineProfile) {
        // No Microsoft session: the engine runs the profile offline and the
        // skin and cape come straight from the account folder.
        unsetenv("HORIZON_SESSION_FILE");
        [files removeItemAtPath:sessionPath error:nil];
        setenv("HORIZON_PLAYER_NAME", [(NSString *)offlineProfile[@"name"] UTF8String], 1);
        NSString *skinPath = NCLRString(offlineProfile[@"skin"]);
        if (skinPath.length > 0 && [files fileExistsAtPath:skinPath]) {
            setenv("HORIZON_OFFLINE_SKIN", skinPath.UTF8String, 1);
            setenv("HORIZON_OFFLINE_SKIN_MODEL",
                   [offlineProfile[@"slim"] boolValue] ? "slim" : "classic", 1);
        }
        NSString *capePath = NCLRString(offlineProfile[@"cape"]);
        if (capePath.length > 0 && [files fileExistsAtPath:capePath]) {
            setenv("HORIZON_OFFLINE_CAPE", capePath.UTF8String, 1);
        }
    } else {
        NSData *sessionData = [NSJSONSerialization dataWithJSONObject:@{
            @"name": auth.name, @"uuid": auth.uuid, @"access_token": auth.token, @"user_type": @"msa"
        } options:0 error:nil];
        if (![sessionData writeToFile:sessionPath options:NSDataWritingAtomic | NSDataWritingFileProtectionCompleteUntilFirstUserAuthentication error:nil] ||
            ![files setAttributes:@{NSFilePosixPermissions: @0600} ofItemAtPath:sessionPath error:nil]) {
            [files removeItemAtPath:sessionPath error:nil];
            [self showLaunchError:@"无法建立正版游戏会话，请检查设备可用空间。"];
            return;
        }
        setenv("HORIZON_SESSION_FILE", sessionPath.UTF8String, 1);
        unsetenv("HORIZON_PLAYER_NAME");
        NSDictionary *appearance = NCLRReadAppearance(auth.uuid);
        NSString *skinPath = NCLRTextureCache(auth.uuid, @"skin.png");
        NSString *capePath = NCLRTextureCache(auth.uuid, @"cape.png");
        NSDictionary *skin = NCLRActiveTexture(appearance, @"skins");
        if (skin && skinPath && [files fileExistsAtPath:skinPath]) {
            setenv("HORIZON_OFFLINE_SKIN", skinPath.UTF8String, 1);
            BOOL slim = [NCLRString(skin[@"variant"]).lowercaseString isEqualToString:@"slim"];
            setenv("HORIZON_OFFLINE_SKIN_MODEL", slim ? "slim" : "classic", 1);
        }
        if (NCLRActiveTexture(appearance, @"capes") && capePath && [files fileExistsAtPath:capePath]) {
            setenv("HORIZON_OFFLINE_CAPE", capePath.UTF8String, 1);
        }
    }
    NSInteger screenLimit = self.view.window.screen.maximumFramesPerSecond;
    BOOL highRefresh = screenLimit >= 120 && !NSProcessInfo.processInfo.isLowPowerModeEnabled;
    setenv("HORIZON_IOS_FPS", highRefresh ? "120" : "60", 1);
    unsetenv("HORIZON_NO_AUDIO");
    NCLRGameAudioActive = YES;
    NCLRConfigureAudioSessionForMixing();
    setenv("HORIZON_NO_DISCORD", "1", 1);
    // This call starts winit only now. The patched winit attaches to the
    // already-running UIApplication and drives its loop without a second
    // UIApplicationMain.
    UIWindow *launcherWindow = self.view.window;
    launcherWindow.userInteractionEnabled = NO;
    [launcherWindow resignKeyWindow];
    launcherWindow.hidden = YES;
    NCLRDisplayCadence *cadence = [NCLRDisplayCadence new];
    CADisplayLink *display = [CADisplayLink displayLinkWithTarget:cadence selector:@selector(displayTick:)];
    display.preferredFrameRateRange = highRefresh ? CAFrameRateRangeMake(80, 120, 120)
                                                 : CAFrameRateRangeMake(30, 60, 60);
    [display addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
    NCLRInputPreferences *input = NCLRInputPreferences.shared;
    if (input.gyroEnabled) {
        [NCLRGyro.shared startWithScene:launcherWindow.windowScene
                            sensitivity:input.gyroSensitivity
                                invertX:input.gyroInvertX
                                invertY:input.gyroInvertY];
    }
    // The engine reports load failures on stderr; on a phone that goes to the
    // system log, which the person cannot read. Keep a copy beside the game
    // files so a failing world can be diagnosed from the device.
    NSString *engineLog = [NCLRDocuments() stringByAppendingPathComponent:@"engine.log"];
    int logHandle = open(engineLog.fileSystemRepresentation, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (logHandle >= 0) {
        dup2(logHandle, STDOUT_FILENO);
        dup2(logHandle, STDERR_FILENO);
        close(logHandle);
        fprintf(stderr, "NCLR engine start %s\n", NSDate.date.description.UTF8String);
        fflush(stderr);
    }
    [[NCLRHardwareInput shared] start];
    // The engine picks HDR10 whenever the surface's colorspaces list it, and an
    // SDR panel can still list it; on those screens the HDR10 frame presented
    // black. "off" matches no HDR output name, so the renderer stays SDR.
    BOOL displayHDR = NCLRDisplayOffersHDR();
    if (displayHDR) {
        unsetenv("HORIZON_HDR_OUTPUT");
    } else {
        setenv("HORIZON_HDR_OUTPUT", "off", 1);
    }
    NCLRLog(@"engine start: resources=%@ display_hdr=%d refresh=%ld",
            resources.lastPathComponent, displayHDR, (long)screenLimit);
    int result = horizon_ios_run(resources.UTF8String, game.UTF8String);
    unsetenv("HORIZON_IOS_TOUCH_CONTROLLER");
    NCLRLog(@"engine returned %d", result);
    [[NCLRHardwareInput shared] stop];
    NCLRHideGameWindows();
    [NCLRGyro.shared stop];
    [display invalidate];
    unsetenv("HORIZON_SESSION_FILE");
    [files removeItemAtPath:sessionPath error:nil];
    NCLRGameAudioActive = NO;
    // Hand the output back so a player that was paused by the game (Apple
    // Music, a picture-in-picture video) can resume the moment it closes.
    [[AVAudioSession sharedInstance] setActive:NO
                                   withOptions:AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation
                                         error:nil];
    launcherWindow.userInteractionEnabled = YES;
    [launcherWindow makeKeyAndVisible];
    if (result != 0) [self showLaunchError:@"引擎未接受启动请求，请重新登录或重新启动应用。"];
}

- (void)prepareProgress:(NSNotification *)note {
    self.prepareStatusLabel.text = note.userInfo[@"line"];
    [self updateLaunchControlsAnimated:YES];
}

- (void)prepareFinished:(NSNotification *)note {
    self.prepareStatusLabel.text = note.userInfo[@"status"];
    [self updateLaunchControlsAnimated:YES];
}

- (void)dealloc {
    [[NSNotificationCenter defaultCenter] removeObserver:self];
}

static BOOL NCLRImportingBundledResources = NO;

// A local build can carry the prepared resource tree beside the executable
// (BUNDLE_RESOURCES at build time). Import it into Documents once, so the
// device never downloads or exports the game data. YES when an import started;
// launchTapped runs again when it finishes.
- (BOOL)importBundledResourcesIfAvailable {
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *bundled = [[[NSBundle mainBundle] resourcePath]
        stringByAppendingPathComponent:@"horizon-client/26.3"];
    if (![files fileExistsAtPath:[bundled stringByAppendingPathComponent:@"horizon-resources.json"]]) {
        return NO;
    }
    if (NCLRImportingBundledResources) return YES;
    NCLRImportingBundledResources = YES;
    self.prepareStatusLabel.text = @"Importing bundled game data...";
    [self updateLaunchControlsAnimated:YES];
    [self performSelectorInBackground:@selector(importBundledResourcesNow) withObject:nil];
    return YES;
}

- (void)importBundledResourcesNow {
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *bundled = [[[NSBundle mainBundle] resourcePath]
        stringByAppendingPathComponent:@"horizon-client/26.3"];
    NSString *resources = [NCLRDocuments() stringByAppendingPathComponent:@"horizon-client/26.3"];
    NSError *error = nil;
    [files createDirectoryAtPath:[resources stringByDeletingLastPathComponent]
     withIntermediateDirectories:YES attributes:nil error:nil];
    [files removeItemAtPath:resources error:nil];
    [files copyItemAtPath:bundled toPath:resources error:&error];
    // A half-copied tree must not look prepared on the next launch.
    if (error) [files removeItemAtPath:resources error:nil];
    [self performSelectorOnMainThread:@selector(importBundledResourcesFinished:)
                           withObject:error waitUntilDone:NO];
}

- (void)importBundledResourcesFinished:(NSError *)error {
    NCLRImportingBundledResources = NO;
    self.prepareStatusLabel.text = @"";
    [self updateLaunchControlsAnimated:YES];
    if (error) {
        [self showLaunchError:[@"Could not import bundled game data: "
            stringByAppendingString:error.localizedDescription ?: @"unknown error"]];
        return;
    }
    if (!self.viewIfLoaded.window) return;
    [self launchTapped];
}

// A package can carry mods beside the executable (mods/nclrvoice/nclrvoice.hmod
// copied into the bundle by ios/build.sh). Copy the ones the player does not have
// yet into Documents/horizon-mods, where the launcher and the engine look.
- (void)importBundledModsIfAny {
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *bundled = [[[NSBundle mainBundle] resourcePath]
        stringByAppendingPathComponent:@"horizon-mods"];
    NSArray<NSString *> *names = [files contentsOfDirectoryAtPath:bundled error:nil];
    if (names.count == 0) return;
    NSString *mods = [NCLRDocuments() stringByAppendingPathComponent:@"horizon-mods"];
    [files createDirectoryAtPath:mods withIntermediateDirectories:YES attributes:nil error:nil];
    for (NSString *name in names) {
        if (![name.pathExtension.lowercaseString isEqualToString:@"hmod"]) continue;
        NSString *target = [mods stringByAppendingPathComponent:name];
        if ([files fileExistsAtPath:target]) continue;
        [files copyItemAtPath:[bundled stringByAppendingPathComponent:name]
                       toPath:target error:nil];
    }
}

- (void)prepareResources {
    if (NCLRResourcePreparer.shared.preparing) return;
    self.prepareStatusLabel.text = @"正在检查游戏资源…";
    [[NCLRResourcePreparer shared] prepareWithProgress:nil completion:^(NSString *error) {
        if (!self.viewIfLoaded.window || [error isEqualToString:@"下载已取消"]) return;
        if (error.length > 0) {
            UIAlertController *fail = [UIAlertController alertControllerWithTitle:@"资源准备失败"
                                                                           message:error
                                                                    preferredStyle:UIAlertControllerStyleAlert];
            [fail addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
            [self presentViewController:fail animated:YES completion:nil];
        } else {
            [self launchTapped];
        }
    }];
    [self updateLaunchControlsAnimated:YES];
}
@end

@interface NCLRVersionsController : NCLRPageController
@property (nonatomic, strong) UIView *prepareCard;
@property (nonatomic, strong) UIProgressView *prepareBar;
@property (nonatomic, strong) UILabel *prepareLabel;
@property (nonatomic, strong) UIButton *cancelPrepare;
@end

@implementation NCLRVersionsController
- (void)viewDidLoad {
    [super viewDidLoad];
    [self setupPage];
    [self.stack addArrangedSubview:[self headerWithTitle:@"版本"
                                                subtitle:@"选择、创建和管理游戏配置"
                                             actionTitle:@"添加版本" action:@selector(addVersion)]];
    NCLRStore *store = NCLRStore.shared;
    for (NCLRVersion *version in store.versions) {
        UIView *card = [self card];
        UIView *row = [self rowWithTitle:version.name
                                 detail:[NSString stringWithFormat:@"%@ · %@ · %@",
                                    version.gameVersion, version.loader,
                                    version.installed ? @"已安装" : @"仅配置"]];
        NSString *selectTitle = [version.identifier isEqualToString:store.selectedVersion]
            ? @"当前" : @"选择";
        UIButton *select = [self button:selectTitle
                                     action:@selector(selectTapped:) primary:NO];
        select.tag = [store.versions indexOfObject:version];
        [card addSubview:row];
        [card addSubview:select];
        [NSLayoutConstraint activateConstraints:@[
            [row.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:16.0],
            [row.topAnchor constraintEqualToAnchor:card.topAnchor constant:14.0],
            [row.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-14.0],
            [row.trailingAnchor constraintLessThanOrEqualToAnchor:select.leadingAnchor constant:-12.0],
            [select.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-14.0],
            [select.centerYAnchor constraintEqualToAnchor:card.centerYAnchor],
            [select.widthAnchor constraintEqualToConstant:80.0],
        ]];
        [self.stack addArrangedSubview:card];
    }
    UIView *prepare = [self card];
    prepare.hidden = YES;
    UILabel *prepareLabel = [self label:@"准备游戏资源"
                                  size:11.0 weight:UIFontWeightSemibold
                                 color:NCLRColor(0.92, 0.92, 0.92, 1.0)];
    UIButton *cancelPrepare = [self button:@"取消" action:@selector(cancelPrepareTapped) primary:NO];
    cancelPrepare.titleLabel.font = [UIFont systemFontOfSize:11.0 weight:UIFontWeightSemibold];
    [prepare addSubview:cancelPrepare];
    UIProgressView *prepareBar = [[UIProgressView alloc] initWithProgressViewStyle:UIProgressViewStyleDefault];
    prepareBar.translatesAutoresizingMaskIntoConstraints = NO;
    prepareBar.progressTintColor = NCLRColor(0.25, 0.75, 0.48, 1.0);
    prepareBar.trackTintColor = NCLRColor(0.95, 0.95, 0.95, 0.17);
    [prepare addSubview:prepareLabel];
    [prepare addSubview:prepareBar];
    [NSLayoutConstraint activateConstraints:@[
        [prepareLabel.leadingAnchor constraintEqualToAnchor:prepare.leadingAnchor constant:16.0],
        [prepareLabel.trailingAnchor constraintLessThanOrEqualToAnchor:cancelPrepare.leadingAnchor constant:-8.0],
        [cancelPrepare.trailingAnchor constraintEqualToAnchor:prepare.trailingAnchor constant:-14.0],
        [cancelPrepare.centerYAnchor constraintEqualToAnchor:prepare.centerYAnchor],
        [cancelPrepare.widthAnchor constraintEqualToConstant:56.0],
        [cancelPrepare.heightAnchor constraintGreaterThanOrEqualToConstant:44.0],
        [prepare.heightAnchor constraintGreaterThanOrEqualToConstant:56.0],
        [prepareLabel.topAnchor constraintEqualToAnchor:prepare.topAnchor constant:13.0],
        [prepareBar.leadingAnchor constraintEqualToAnchor:prepare.leadingAnchor constant:16.0],
        [prepareBar.trailingAnchor constraintEqualToAnchor:cancelPrepare.leadingAnchor constant:-8.0],
        [prepareBar.topAnchor constraintEqualToAnchor:prepareLabel.bottomAnchor constant:9.0],
        [prepareBar.bottomAnchor constraintEqualToAnchor:prepare.bottomAnchor constant:-14.0],
    ]];
    self.prepareCard = prepare;
    self.prepareLabel = prepareLabel;
    self.cancelPrepare = cancelPrepare;
    self.prepareBar = prepareBar;
    [self.stack addArrangedSubview:prepare];
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(prepareProgress:)
                                                 name:NCLRPrepareProgressNotification
                                               object:nil];
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(prepareFinished:)
                                                 name:NCLRPrepareFinishedNotification
                                               object:nil];
    if (NCLRResourcePreparer.shared.preparing) {
        prepare.hidden = NO;
        prepareLabel.text = NCLRResourcePreparer.shared.lastLine ?: @"准备游戏资源";
        prepareBar.progress = NCLRResourcePreparer.shared.progressValue;
        cancelPrepare.enabled = NCLRResourcePreparer.shared.cancellable && !NCLRResourcePreparer.shared.cancelRequested;
        prepare.hidden = NCLRResourcePreparer.shared.cancelRequested;
    }

    UILabel *note = [self label:@"版本配置会保存在本机。实际下载、校验和游戏启动由游戏端完成；启动器不绑定引擎生命周期。"
                            size:10.0 weight:UIFontWeightRegular
                           color:NCLRColor(0.50, 0.50, 0.50, 1.0)];
    [self.stack addArrangedSubview:note];
}

- (void)prepareProgress:(NSNotification *)note {
    self.prepareCard.hidden = NO;
    self.prepareLabel.text = note.userInfo[@"line"] ?: @"准备游戏资源";
    self.prepareBar.progress = NCLRResourcePreparer.shared.progressValue;
    self.cancelPrepare.enabled = NCLRResourcePreparer.shared.cancellable;
}

- (void)prepareFinished:(NSNotification *)note {
    self.prepareCard.hidden = YES;
    self.cancelPrepare.enabled = YES;
}

- (void)dealloc {
    [[NSNotificationCenter defaultCenter] removeObserver:self];
}

- (void)cancelPrepareTapped {
    [[NCLRResourcePreparer shared] cancel];
    self.prepareCard.hidden = YES;
    self.cancelPrepare.enabled = NO;
}

- (void)addVersion {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"添加版本"
                                                                   message:@"创建本地配置。真实文件安装会由游戏端完成。"
                                                            preferredStyle:UIAlertControllerStyleAlert];
    [alert addTextFieldWithConfigurationHandler:^(UITextField *field) {
        field.placeholder = @"名称，例如 Fabric 26.3";
    }];
    [alert addTextFieldWithConfigurationHandler:^(UITextField *field) {
        field.placeholder = @"游戏版本，例如 26.3";
        field.text = @"26.3";
    }];
    [alert addTextFieldWithConfigurationHandler:^(UITextField *field) {
        field.placeholder = @"加载器：Vanilla / Fabric / Forge / NeoForge";
        field.text = @"Vanilla";
    }];
    [alert addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    [alert addAction:[UIAlertAction actionWithTitle:@"创建" style:UIAlertActionStyleDefault
        handler:^(UIAlertAction *action) {
            NSString *name = alert.textFields[0].text;
            NSString *game = alert.textFields[1].text;
            NSString *loader = alert.textFields[2].text;
            [NCLRStore.shared addVersionNamed:name game:game loader:loader];
            if (self.onDataChanged) self.onDataChanged();
        }]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)selectTapped:(UIButton *)sender {
    if (sender.tag < 0 || sender.tag >= (NSInteger)NCLRStore.shared.versions.count) {
        return;
    }
    [NCLRStore.shared selectVersion:NCLRStore.shared.versions[sender.tag]];
    if (self.onDataChanged) self.onDataChanged();
}
@end

@interface NCLRModsController : NCLRPageController <UIDocumentPickerDelegate>
@end

@implementation NCLRModsController
- (void)viewDidLoad {
    [super viewDidLoad];
    [self setupPage];
    [self.stack addArrangedSubview:[self headerWithTitle:@"模组"
                                                subtitle:@"导入、启用和删除本地模组"
                                             actionTitle:@"导入模组" action:@selector(importTapped)]];
    NSString *refusals = NCLRWasmRefusalText();
    if (refusals.length > 0) {
        UIView *warning = [self card];
        UILabel *title = [self label:@"WASM 行为未加载，相关模组内容已禁用"
                                  size:12.0 weight:UIFontWeightSemibold
                                 color:NCLRColor(0.95, 0.42, 0.42, 1.0)];
        UILabel *body = [self label:refusals
                                size:10.0 weight:UIFontWeightRegular
                               color:NCLRColor(0.78, 0.62, 0.62, 1.0)];
        body.numberOfLines = 0;
        UIStackView *stack = [[UIStackView alloc] initWithArrangedSubviews:@[title, body]];
        stack.axis = UILayoutConstraintAxisVertical;
        stack.spacing = 5.0;
        stack.translatesAutoresizingMaskIntoConstraints = NO;
        [warning addSubview:stack];
        [NSLayoutConstraint activateConstraints:@[
            [stack.leadingAnchor constraintEqualToAnchor:warning.leadingAnchor constant:16.0],
            [stack.trailingAnchor constraintEqualToAnchor:warning.trailingAnchor constant:-16.0],
            [stack.topAnchor constraintEqualToAnchor:warning.topAnchor constant:14.0],
            [stack.bottomAnchor constraintEqualToAnchor:warning.bottomAnchor constant:-14.0],
        ]];
        [self.stack addArrangedSubview:warning];
    }

    NCLRStore *store = NCLRStore.shared;
    if (store.mods.count == 0) {
        UIView *card = [self card];
        UILabel *empty = [self label:@"还没有模组。点击右上角导入 .hmod 文件；Java .jar 不会被 Horizon 加载。"
                                size:13.0 weight:UIFontWeightRegular
                               color:NCLRColor(0.65, 0.65, 0.65, 1.0)];
        [card addSubview:empty];
        [NSLayoutConstraint activateConstraints:@[
            [empty.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:16.0],
            [empty.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-16.0],
            [empty.topAnchor constraintEqualToAnchor:card.topAnchor constant:18.0],
            [empty.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-18.0],
        ]];
        [self.stack addArrangedSubview:card];
    }
    for (NCLRMod *mod in store.mods) {
        UIView *card = [self card];
        UILabel *name = [self label:mod.name size:14.0 weight:UIFontWeightSemibold
                              color:NCLRColor(0.96, 0.96, 0.96, 1.0)];
        UILabel *detail = [self label:[NSString stringWithFormat:@"horizon-mods/%@ · %llu KB", mod.name, mod.size / 1024]
                                 size:10.0 weight:UIFontWeightRegular
                                color:NCLRColor(0.62, 0.62, 0.62, 1.0)];
        UISwitch *toggle = [[UISwitch alloc] init];
        toggle.translatesAutoresizingMaskIntoConstraints = NO;
        toggle.on = mod.enabled;
        toggle.tag = [store.mods indexOfObject:mod];
        [toggle addTarget:self action:@selector(toggleChanged:) forControlEvents:UIControlEventValueChanged];
        [card addSubview:name];
        [card addSubview:detail];
        [card addSubview:toggle];
        [NSLayoutConstraint activateConstraints:@[
            [name.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:16.0],
            [name.topAnchor constraintEqualToAnchor:card.topAnchor constant:12.0],
            [name.trailingAnchor constraintLessThanOrEqualToAnchor:toggle.leadingAnchor constant:-12.0],
            [detail.leadingAnchor constraintEqualToAnchor:name.leadingAnchor],
            [detail.topAnchor constraintEqualToAnchor:name.bottomAnchor constant:3.0],
            [detail.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-12.0],
            [toggle.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-16.0],
            [toggle.centerYAnchor constraintEqualToAnchor:card.centerYAnchor],
        ]];
        [self.stack addArrangedSubview:card];
    }
    UILabel *note = [self label:@"导入目录：Documents/horizon-mods。列表显示已导入文件名；实际加载由游戏端完成。"
                            size:10.0 weight:UIFontWeightRegular
                           color:NCLRColor(0.50, 0.50, 0.50, 1.0)];
    [self.stack addArrangedSubview:note];
}

- (void)importTapped {
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initWithDocumentTypes:@[@"public.data"] inMode:UIDocumentPickerModeImport];
    picker.delegate = self;
    picker.allowsMultipleSelection = NO;
    [self presentViewController:picker animated:YES completion:nil];
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller
    didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    NSString *error = nil;
    if (![NCLRStore.shared importModAtURL:urls.firstObject error:&error]) {
        UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"导入失败"
                                                                       message:error ?: @"无法导入"
                                                                preferredStyle:UIAlertControllerStyleAlert];
        [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
        [self presentViewController:alert animated:YES completion:nil];
        return;
    }
    if (self.onDataChanged) self.onDataChanged();
}

- (void)toggleChanged:(UISwitch *)sender {
    if (sender.tag < 0 || sender.tag >= (NSInteger)NCLRStore.shared.mods.count) {
        return;
    }
    [NCLRStore.shared setMod:NCLRStore.shared.mods[sender.tag] enabled:sender.on];
}
@end

@interface NCLRPackController : NCLRPageController <UIDocumentPickerDelegate>
@property (nonatomic, copy) NSString *pageTitle;
@property (nonatomic, copy) NSString *pageSubtitle;
@property (nonatomic, copy) NSString *directoryName;
@property (nonatomic, copy) NSString *emptyText;
@property (nonatomic, copy) NSString *noteText;
@property (nonatomic, copy) NSArray<NSString *> *extensions;
@end

@implementation NCLRPackController
- (NSString *)directoryPath {
    NSString *path = [NCLRDocuments() stringByAppendingPathComponent:self.directoryName ?: @""];
    NCLRCreateDirectory(path);
    return path;
}

- (BOOL)acceptsURL:(NSURL *)url {
    NSNumber *isDirectory = nil;
    [url getResourceValue:&isDirectory forKey:NSURLIsDirectoryKey error:nil];
    if (isDirectory.boolValue) {
        return YES;
    }
    NSString *ext = url.pathExtension.lowercaseString;
    return [self.extensions containsObject:ext];
}

- (void)viewDidLoad {
    [super viewDidLoad];
    [self setupPage];
    [self.stack addArrangedSubview:[self headerWithTitle:self.pageTitle ?: @"文件"
                                                subtitle:self.pageSubtitle ?: @"导入本地文件"
                                             actionTitle:@"导入" action:@selector(importTapped)]];
    NSArray<NSString *> *files = [[NSFileManager defaultManager]
        contentsOfDirectoryAtPath:self.directoryPath error:nil];
    NSMutableArray<NSString *> *shown = [NSMutableArray array];
    for (NSString *file in files) {
        if ([file hasPrefix:@"."]) {
            continue;
        }
        NSString *path = [self.directoryPath stringByAppendingPathComponent:file];
        BOOL directory = NO;
        [[NSFileManager defaultManager] fileExistsAtPath:path isDirectory:&directory];
        NSString *ext = file.pathExtension.lowercaseString;
        if (!directory && ![self.extensions containsObject:ext]) {
            continue;
        }
        [shown addObject:file];
    }
    [shown sortUsingSelector:@selector(localizedCaseInsensitiveCompare:)];
    if (shown.count == 0) {
        UIView *card = [self card];
        UILabel *empty = [self label:self.emptyText ?: @"还没有文件。点击右上角导入。"
                                size:13.0 weight:UIFontWeightRegular
                               color:NCLRColor(0.65, 0.65, 0.65, 1.0)];
        [card addSubview:empty];
        [NSLayoutConstraint activateConstraints:@[
            [empty.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:16.0],
            [empty.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-16.0],
            [empty.topAnchor constraintEqualToAnchor:card.topAnchor constant:18.0],
            [empty.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-18.0],
        ]];
        [self.stack addArrangedSubview:card];
    }
    for (NSString *file in shown) {
        NSString *path = [self.directoryPath stringByAppendingPathComponent:file];
        NSDictionary *attributes = [[NSFileManager defaultManager] attributesOfItemAtPath:path error:nil];
        unsigned long long size = [attributes[NSFileSize] unsignedLongLongValue];
        BOOL directory = [attributes[NSFileType] isEqualToString:NSFileTypeDirectory];
        UIView *card = [self card];
        UILabel *name = [self label:file size:14.0 weight:UIFontWeightSemibold
                              color:NCLRColor(0.96, 0.96, 0.96, 1.0)];
        NSString *detailText = directory
            ? [NSString stringWithFormat:@"%@/%@ · 文件夹", self.directoryName, file]
            : [NSString stringWithFormat:@"%@/%@ · %llu KB", self.directoryName, file, size / 1024];
        UILabel *detail = [self label:detailText size:10.0 weight:UIFontWeightRegular
                                color:NCLRColor(0.62, 0.62, 0.62, 1.0)];
        [card addSubview:name];
        [card addSubview:detail];
        [NSLayoutConstraint activateConstraints:@[
            [name.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:16.0],
            [name.trailingAnchor constraintLessThanOrEqualToAnchor:card.trailingAnchor constant:-16.0],
            [name.topAnchor constraintEqualToAnchor:card.topAnchor constant:12.0],
            [detail.leadingAnchor constraintEqualToAnchor:name.leadingAnchor],
            [detail.trailingAnchor constraintLessThanOrEqualToAnchor:card.trailingAnchor constant:-16.0],
            [detail.topAnchor constraintEqualToAnchor:name.bottomAnchor constant:3.0],
            [detail.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-12.0],
        ]];
        [self.stack addArrangedSubview:card];
    }
    UILabel *note = [self label:(self.noteText ?: [NSString stringWithFormat:@"目录：Documents/%@", self.directoryName])
                            size:10.0 weight:UIFontWeightRegular
                           color:NCLRColor(0.50, 0.50, 0.50, 1.0)];
    [self.stack addArrangedSubview:note];
}

- (void)importTapped {
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initWithDocumentTypes:@[@"public.data"] inMode:UIDocumentPickerModeImport];
    picker.delegate = self;
    picker.allowsMultipleSelection = NO;
    [self presentViewController:picker animated:YES completion:nil];
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller
    didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    NSURL *url = urls.firstObject;
    if (url == nil || ![self acceptsURL:url]) {
        UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"导入失败"
                                                                       message:[NSString stringWithFormat:@"只接受这些格式：%@",
                                                                                 [self.extensions componentsJoinedByString:@", "]]
                                                                preferredStyle:UIAlertControllerStyleAlert];
        [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
        [self presentViewController:alert animated:YES completion:nil];
        return;
    }
    BOOL scoped = [url startAccessingSecurityScopedResource];
    NSString *destination = [self.directoryPath stringByAppendingPathComponent:url.lastPathComponent];
    [[NSFileManager defaultManager] removeItemAtPath:destination error:nil];
    NSError *error = nil;
    BOOL ok = [[NSFileManager defaultManager] copyItemAtURL:url
                                                     toURL:[NSURL fileURLWithPath:destination]
                                                     error:&error];
    if (scoped) {
        [url stopAccessingSecurityScopedResource];
    }
    if (!ok) {
        UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"导入失败"
                                                                       message:error.localizedDescription ?: @"无法复制文件"
                                                                preferredStyle:UIAlertControllerStyleAlert];
        [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
        [self presentViewController:alert animated:YES completion:nil];
        return;
    }
    if (self.onDataChanged) self.onDataChanged();
}
@end

@interface NCLRAccountController : NCLRPageController <UIDocumentPickerDelegate>
@end

@implementation NCLRAccountController
- (void)viewDidLoad {
    [super viewDidLoad];
    [self setupPage];
    [self.stack addArrangedSubview:[self headerWithTitle:@"账号" subtitle:@"Microsoft / Minecraft 正版账号"
                                             actionTitle:nil action:nil]];
    NCLRAuth *auth = NCLRAuth.shared;
    BOOL premium = auth.token.length > 0;
    UIView *account = [self card];
    NSString *avatarText = premium ? [(auth.name ?: @"正") substringToIndex:1] : @"N";
    UILabel *avatar = [self label:avatarText
                             size:24.0 weight:UIFontWeightBold
                            color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    avatar.textAlignment = NSTextAlignmentCenter;
    avatar.backgroundColor = [UIColor colorWithWhite:1.0 alpha:0.06];
    avatar.layer.cornerRadius = 0.0;
    avatar.layer.masksToBounds = NO;
    avatar.translatesAutoresizingMaskIntoConstraints = NO;
    UIImageView *avatarImage = [[UIImageView alloc] init];
    avatarImage.translatesAutoresizingMaskIntoConstraints = NO;
    avatarImage.contentMode = UIViewContentModeScaleAspectFit;
    avatarImage.layer.cornerRadius = 0.0;
    avatarImage.layer.masksToBounds = NO;
    avatarImage.hidden = NO;
    [account addSubview:avatarImage];
    NCLRLoadRemoteAvatar(auth.avatarURL, avatarImage, avatar);
    NSString *nameText = premium ? (auth.name ?: @"正版用户") : @"未登录";
    UILabel *name = [self label:nameText
                            size:20.0 weight:UIFontWeightSemibold
                           color:NCLRColor(1.0, 1.0, 1.0, 1.0)];
    NSString *detailText = auth.token.length > 0
        ? @"Minecraft Services token 已保存在 Keychain"
        : @"未登录。登录后才能准备资源并启动游戏。";
    UILabel *detail = [self label:detailText
                             size:11.0 weight:UIFontWeightRegular
                            color:NCLRColor(0.58, 0.58, 0.58, 1.0)];
    NSString *loginText = auth.token.length > 0 ? @"退出登录" : @"登录正式账号";
    UIButton *login = [self button:loginText
                            action:@selector(loginTapped) primary:auth.token.length == 0];
    [account addSubview:avatar];
    [account addSubview:avatarImage];
    [account addSubview:name];
    [account addSubview:detail];
    [account addSubview:login];
    [NSLayoutConstraint activateConstraints:@[
        [avatar.leadingAnchor constraintEqualToAnchor:account.leadingAnchor constant:16.0],
        [avatar.topAnchor constraintEqualToAnchor:account.topAnchor constant:16.0],
        [avatar.widthAnchor constraintEqualToConstant:46.0],
        [avatar.heightAnchor constraintEqualToConstant:46.0],
        [avatarImage.leadingAnchor constraintEqualToAnchor:avatar.leadingAnchor],
        [avatarImage.topAnchor constraintEqualToAnchor:avatar.topAnchor],
        [avatarImage.widthAnchor constraintEqualToAnchor:avatar.widthAnchor],
        [avatarImage.heightAnchor constraintEqualToAnchor:avatar.heightAnchor],
        [name.leadingAnchor constraintEqualToAnchor:avatar.trailingAnchor constant:12.0],
        [name.topAnchor constraintEqualToAnchor:avatar.topAnchor constant:1.0],
        [name.trailingAnchor constraintEqualToAnchor:account.trailingAnchor constant:-16.0],
        [detail.leadingAnchor constraintEqualToAnchor:name.leadingAnchor],
        [detail.topAnchor constraintEqualToAnchor:name.bottomAnchor constant:4.0],
        [detail.trailingAnchor constraintEqualToAnchor:account.trailingAnchor constant:-16.0],
        [login.leadingAnchor constraintEqualToAnchor:account.leadingAnchor constant:16.0],
        [login.trailingAnchor constraintEqualToAnchor:account.trailingAnchor constant:-16.0],
        [login.topAnchor constraintEqualToAnchor:avatar.bottomAnchor constant:14.0],
        [login.bottomAnchor constraintEqualToAnchor:account.bottomAnchor constant:-16.0],
    ]];
    [self.stack addArrangedSubview:account];
    [self.stack addArrangedSubview:[self skinCard]];
}

- (UIView *)skinCard {
    NCLRAuth *auth = NCLRAuth.shared;
    BOOL premium = auth.token.length > 0;
    NSDictionary *offline = auth.offlineProfile ?: NCLRActiveOfflineProfile();
    BOOL available = premium || offline != nil;
    NSDictionary *skin = NCLRActiveSkin();
    UIView *card = [self card];

    UILabel *title = [self eyebrow:@"皮肤"];
    NSString *detailText = premium
        ? @"导入或选择皮肤后同步到 Microsoft 账号，其他玩家看到的就是它。"
        : (available ? @"离线账号：皮肤只保存在本机，其他玩家看不到。"
                     : @"登录正版账号或添加离线账号后才能设置皮肤。");
    UILabel *detail = [self label:detailText size:11.0 weight:UIFontWeightRegular
                            color:NCLRColor(0.62, 0.62, 0.64, 1.0)];
    detail.numberOfLines = 0;

    UIImageView *preview = [[UIImageView alloc] init];
    preview.translatesAutoresizingMaskIntoConstraints = NO;
    preview.backgroundColor = NCLRColor(0.12, 0.12, 0.13, 1.0);
    preview.layer.cornerRadius = 10.0;
    preview.clipsToBounds = YES;
    preview.contentMode = UIViewContentModeScaleAspectFit;
    UIImage *activeImage = skin ? [UIImage imageWithContentsOfFile:NCLRSkinPath(skin)] : nil;
    preview.image = activeImage ? NCLRSkinHeadImage(activeImage) : nil;

    UILabel *name = [self label:(skin ? (NCLRString(skin[@"name"]) ?: @"已导入皮肤")
                                     : @"还没有导入皮肤")
                            size:15.0 weight:UIFontWeightSemibold
                           color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    name.lineBreakMode = NSLineBreakByTruncatingTail;
    UILabel *model = [self label:(skin ? (NCLRSkinIsSlim(skin) ? @"细手臂（slim）" : @"经典（classic）")
                                     : @"经典（classic）")
                           size:11.0 weight:UIFontWeightRegular
                          color:NCLRColor(0.62, 0.62, 0.64, 1.0)];
    UIStackView *texts = [[UIStackView alloc] initWithArrangedSubviews:@[name, model]];
    texts.axis = UILayoutConstraintAxisVertical;
    texts.spacing = 4.0;
    UIStackView *top = [[UIStackView alloc] initWithArrangedSubviews:@[preview, texts]];
    top.axis = UILayoutConstraintAxisHorizontal;
    top.spacing = 12.0;
    top.alignment = UIStackViewAlignmentCenter;

    UISegmentedControl *variant = [[UISegmentedControl alloc] initWithItems:@[@"经典", @"细手臂"]];
    variant.selectedSegmentIndex = NCLRSkinIsSlim(skin) ? 1 : 0;
    variant.enabled = skin != nil;
    [variant addTarget:self action:@selector(skinVariantChanged:)
      forControlEvents:UIControlEventValueChanged];

    UIButton *import = [self button:@"导入皮肤（64×64 或 64×32 PNG）"
                             action:@selector(importSkinTapped) primary:YES];
    import.enabled = available;
    UIButton *apply = [self button:premium ? @"同步到 Microsoft 账号" : @"保存到本机账号"
                            action:@selector(applySkinTapped) primary:NO];
    apply.enabled = available && skin != nil;

    UIStackView *thumbs = [[UIStackView alloc] init];
    thumbs.axis = UILayoutConstraintAxisHorizontal;
    thumbs.spacing = 8.0;
    thumbs.alignment = UIStackViewAlignmentCenter;
    for (NSDictionary *entry in NCLRSkins()) {
        UIImage *image = [UIImage imageWithContentsOfFile:NCLRSkinPath(entry) ?: @""];
        UIButton *thumb = [UIButton buttonWithType:UIButtonTypeCustom];
        thumb.translatesAutoresizingMaskIntoConstraints = NO;
        thumb.backgroundColor = NCLRColor(0.12, 0.12, 0.13, 1.0);
        thumb.layer.cornerRadius = 8.0;
        thumb.clipsToBounds = YES;
        [thumb setImage:NCLRSkinHeadImage(image) forState:UIControlStateNormal];
        thumb.imageView.contentMode = UIViewContentModeScaleAspectFit;
        thumb.accessibilityIdentifier = NCLRString(entry[@"id"]);
        if ([entry[@"id"] isEqual:skin[@"id"]]) {
            UIColor *accent = NCLRAccent();
            thumb.layer.borderWidth = 2.0;
            thumb.layer.borderColor = accent.CGColor;
        }
        [thumb addTarget:self action:@selector(skinThumbTapped:)
        forControlEvents:UIControlEventTouchUpInside];
        [thumb.widthAnchor constraintEqualToConstant:46.0].active = YES;
        [thumb.heightAnchor constraintEqualToConstant:46.0].active = YES;
        [thumbs addArrangedSubview:thumb];
    }
    UIScrollView *scroller = [[UIScrollView alloc] init];
    scroller.translatesAutoresizingMaskIntoConstraints = NO;
    scroller.showsHorizontalScrollIndicator = NO;
    [scroller addSubview:thumbs];
    thumbs.translatesAutoresizingMaskIntoConstraints = NO;
    [NSLayoutConstraint activateConstraints:@[
        [thumbs.leadingAnchor constraintEqualToAnchor:scroller.contentLayoutGuide.leadingAnchor],
        [thumbs.trailingAnchor constraintEqualToAnchor:scroller.contentLayoutGuide.trailingAnchor],
        [thumbs.topAnchor constraintEqualToAnchor:scroller.contentLayoutGuide.topAnchor],
        [thumbs.bottomAnchor constraintEqualToAnchor:scroller.contentLayoutGuide.bottomAnchor],
        [thumbs.heightAnchor constraintEqualToAnchor:scroller.frameLayoutGuide.heightAnchor],
        [scroller.heightAnchor constraintEqualToConstant:48.0],
    ]];
    scroller.hidden = NCLRSkins().count == 0;

    UIStackView *content = [[UIStackView alloc] initWithArrangedSubviews:
        @[title, detail, top, variant, import, apply, scroller]];
    content.axis = UILayoutConstraintAxisVertical;
    content.spacing = 10.0;
    content.translatesAutoresizingMaskIntoConstraints = NO;
    [card addSubview:content];
    [NSLayoutConstraint activateConstraints:@[
        [preview.widthAnchor constraintEqualToConstant:56.0],
        [preview.heightAnchor constraintEqualToConstant:56.0],
        [content.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:16.0],
        [content.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-16.0],
        [content.topAnchor constraintEqualToAnchor:card.topAnchor constant:14.0],
        [content.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-14.0],
    ]];
    return card;
}

- (void)skinThumbTapped:(UIButton *)sender {
    NSString *identifier = sender.accessibilityIdentifier;
    if (identifier.length == 0) return;
    NCLRSetActiveSkin(identifier);
    [self applyActiveSkin];
}

- (void)skinVariantChanged:(UISegmentedControl *)sender {
    NSDictionary *skin = NCLRActiveSkin();
    NSString *identifier = NCLRString(skin[@"id"]);
    if (identifier.length == 0) return;
    NCLRUpdateSkinVariant(identifier, sender.selectedSegmentIndex == 1);
    [self applyActiveSkin];
}

- (void)importSkinTapped {
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initWithDocumentTypes:@[@"public.png"] inMode:UIDocumentPickerModeImport];
    picker.delegate = self;
    picker.allowsMultipleSelection = NO;
    [self presentViewController:picker animated:YES completion:nil];
}

- (void)applySkinTapped {
    [self applyActiveSkin];
}

- (void)applyActiveSkin {
    NCLRAuth *auth = NCLRAuth.shared;
    NSDictionary *skin = NCLRActiveSkin();
    NSString *path = NCLRSkinPath(skin);
    NSData *png = path ? [NSData dataWithContentsOfFile:path] : nil;
    if (png.length == 0) {
        [self showSkinMessage:@"先导入一个皮肤再应用。"];
        return;
    }
    if (auth.token.length > 0) {
        [auth uploadSkinData:png variant:(NCLRSkinIsSlim(skin) ? @"slim" : @"classic")
                  completion:^(NSString *error) {
            if (error.length > 0) {
                [self showSkinMessage:error];
                return;
            }
            NCLRCacheSkinForPremium(auth.uuid, skin);
            [self showSkinMessage:@"已同步到 Microsoft 账号。"];
        }];
        return;
    }
    if (NCLRApplySkinToOfflineProfile(skin)) {
        [self showSkinMessage:@"已保存到本机账号。"];
    } else {
        [self showSkinMessage:@"没有可用的离线账号，无法保存皮肤。"];
    }
}

- (void)showSkinMessage:(NSString *)message {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"皮肤"
                                                                   message:message
                                                            preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault
        handler:^(UIAlertAction *action) {
        if (self.onDataChanged) self.onDataChanged();
    }]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller
    didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    (void)controller;
    NSURL *url = urls.firstObject;
    if (url == nil) return;
    BOOL scoped = [url startAccessingSecurityScopedResource];
    NSData *data = [NSData dataWithContentsOfURL:url];
    if (scoped) [url stopAccessingSecurityScopedResource];
    if (!NCLRSkinPngIsValid(data)) {
        [self showSkinMessage:@"皮肤必须是 64×64 或 64×32 的 PNG。"];
        return;
    }
    NSString *file = [NSString stringWithFormat:@"skin-%@.png",
                      NSUUID.UUID.UUIDString.lowercaseString];
    NSString *path = [NCLRSkinsDirectory() stringByAppendingPathComponent:file];
    if (![data writeToFile:path atomically:YES]) {
        [self showSkinMessage:@"无法保存皮肤文件。"];
        return;
    }
    NSMutableDictionary *index = NCLRSkinIndex();
    NSMutableArray *skins = index[@"skins"];
    NSDictionary *current = NCLRActiveSkin();
    [skins insertObject:@{
        @"id": file,
        @"file": file,
        @"name": [url.lastPathComponent stringByDeletingPathExtension] ?: @"皮肤",
        @"variant": NCLRSkinIsSlim(current) ? @"slim" : @"classic",
    } atIndex:0];
    index[@"skins"] = skins;
    index[@"active"] = file;
    NCLRSaveSkinIndex(index);
    [self applyActiveSkin];
}

- (void)configClientId {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"Azure Client ID"
                                                                   message:@"填入你自己的 Azure Application (client) ID。"
                                                            preferredStyle:UIAlertControllerStyleAlert];
    [alert addTextFieldWithConfigurationHandler:^(UITextField *field) {
        field.placeholder = @"00000000-0000-0000-0000-000000000000";
        field.text = NCLRStore.shared.clientId;
        field.autocapitalizationType = UITextAutocapitalizationTypeNone;
    }];
    [alert addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    [alert addAction:[UIAlertAction actionWithTitle:@"保存" style:UIAlertActionStyleDefault
        handler:^(UIAlertAction *action) {
            NCLRStore *store = NCLRStore.shared;
            store.clientId = [alert.textFields.firstObject.text
                stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]] ?: @"";
            [store save];
            if (self.onDataChanged) self.onDataChanged();
        }]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)showLoginProgress {
    if ([self.view viewWithTag:0x4C4F47]) return;
    UIView *mask = [[UIView alloc] init];
    mask.tag = 0x4C4F47;
    mask.translatesAutoresizingMaskIntoConstraints = NO;
    mask.backgroundColor = [UIColor colorWithWhite:0.0 alpha:0.55];
    UIView *card = [[UIView alloc] init];
    card.translatesAutoresizingMaskIntoConstraints = NO;
    card.backgroundColor = NCLRColor(0.10, 0.10, 0.11, 0.98);
    card.layer.cornerRadius = 16.0;
    UILabel *title = [self label:@"登录 Microsoft 账号" size:16
                           weight:UIFontWeightSemibold color:UIColor.whiteColor];
    UILabel *status = [self label:@"正在打开 Microsoft 登录页…" size:12
                            weight:UIFontWeightMedium color:NCLRColor(0.70, 0.70, 0.72, 1)];
    status.tag = 0x535441;
    UIProgressView *bar = [[UIProgressView alloc] initWithProgressViewStyle:UIProgressViewStyleDefault];
    bar.tag = 0x505247;
    bar.progress = 0.06;
    bar.progressTintColor = NCLRAccent();
    bar.trackTintColor = NCLRColor(0.24, 0.24, 0.26, 1);
    bar.translatesAutoresizingMaskIntoConstraints = NO;
    [card addSubview:title];
    [card addSubview:status];
    [card addSubview:bar];
    [mask addSubview:card];
    [self.view addSubview:mask];
    [NSLayoutConstraint activateConstraints:@[
        [mask.leadingAnchor constraintEqualToAnchor:self.view.leadingAnchor],
        [mask.trailingAnchor constraintEqualToAnchor:self.view.trailingAnchor],
        [mask.topAnchor constraintEqualToAnchor:self.view.topAnchor],
        [mask.bottomAnchor constraintEqualToAnchor:self.view.bottomAnchor],
        [card.centerXAnchor constraintEqualToAnchor:mask.centerXAnchor],
        [card.centerYAnchor constraintEqualToAnchor:mask.centerYAnchor],
        [card.widthAnchor constraintEqualToConstant:300],
        [title.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:20],
        [title.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-20],
        [title.topAnchor constraintEqualToAnchor:card.topAnchor constant:20],
        [status.leadingAnchor constraintEqualToAnchor:title.leadingAnchor],
        [status.trailingAnchor constraintEqualToAnchor:title.trailingAnchor],
        [status.topAnchor constraintEqualToAnchor:title.bottomAnchor constant:8],
        [bar.leadingAnchor constraintEqualToAnchor:title.leadingAnchor],
        [bar.trailingAnchor constraintEqualToAnchor:title.trailingAnchor],
        [bar.topAnchor constraintEqualToAnchor:status.bottomAnchor constant:16],
        [bar.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-22],
    ]];
    mask.alpha = 0.0;
    [UIView animateWithDuration:0.18 animations:^{ mask.alpha = 1.0; }];
}

- (void)updateLoginProgress:(CGFloat)fraction status:(NSString *)status {
    UIView *mask = [self.view viewWithTag:0x4C4F47];
    if (!mask) return;
    UIProgressView *bar = (UIProgressView *)[mask viewWithTag:0x505247];
    UILabel *label = (UILabel *)[mask viewWithTag:0x535441];
    if (status.length > 0) label.text = status;
    [bar setProgress:MAX(0.02, MIN(1.0, fraction)) animated:YES];
}

- (void)hideLoginProgress {
    UIView *mask = [self.view viewWithTag:0x4C4F47];
    if (!mask) return;
    [UIView animateWithDuration:0.18 animations:^{ mask.alpha = 0.0; }
                     completion:^(BOOL finished) { [mask removeFromSuperview]; }];
}

- (void)loginTapped {
    if (NCLRAuth.shared.token.length > 0) {
        [NCLRAuth.shared logout];
        if (self.onDataChanged) self.onDataChanged();
        return;
    }
    if (NCLRStore.shared.clientId.length == 0) {
        NCLRStore.shared.clientId = kNCLRDefaultClientID;
    }
    __weak typeof(self) weakSelf = self;
    [self showLoginProgress];
    NCLRAuth.shared.progressHandler = ^(CGFloat fraction, NSString *status) {
        [weakSelf updateLoginProgress:fraction status:status];
    };
    [NCLRAuth.shared startWithBrowserClientId:NCLRStore.shared.clientId
                             presenter:self
                            completion:^(NSString *token, NSString *name, NSString *error) {
        NCLRAuth.shared.progressHandler = nil;
        [weakSelf hideLoginProgress];
        if (error) {
            UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"登录失败"
                                                                           message:error
                                                                    preferredStyle:UIAlertControllerStyleAlert];
            [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
            [weakSelf presentViewController:alert animated:YES completion:nil];
            return;
        }
        if (weakSelf.onDataChanged) weakSelf.onDataChanged();
    }];
}
@end

@interface NCLRKeyPickerController : UIViewController
@property (nonatomic, copy) void (^onPick)(NSString *key);
+ (void)presentFrom:(UIViewController *)presenter
              title:(NSString *)title
             onPick:(void (^)(NSString *key))onPick;
@end

@implementation NCLRKeyPickerController

+ (void)presentFrom:(UIViewController *)presenter
              title:(NSString *)title
             onPick:(void (^)(NSString *key))onPick {
    NCLRKeyPickerController *picker = [[NCLRKeyPickerController alloc] init];
    picker.onPick = onPick;
    picker.title = title;
    UINavigationController *navigation =
        [[UINavigationController alloc] initWithRootViewController:picker];
    navigation.modalPresentationStyle = UIModalPresentationPageSheet;
    [presenter presentViewController:navigation animated:YES completion:nil];
}

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = NCLRColor(0.04, 0.04, 0.04, 1.0);
    self.navigationItem.title = self.title.length > 0 ? self.title : @"选择按键";
    self.navigationItem.rightBarButtonItem =
        [[UIBarButtonItem alloc] initWithTitle:@"关闭"
                                         style:UIBarButtonItemStylePlain
                                        target:self
                                        action:@selector(close)];
    NSArray<NSArray<NSString *> *> *rows = @[
        @[@"Esc", @"F1", @"F2", @"F3", @"F4", @"F5", @"F6", @"F7"],
        @[@"F8", @"F9", @"F10", @"F11", @"F12", @"PrtSc", @"Pause"],
        @[@"`", @"1", @"2", @"3", @"4", @"5", @"6", @"7", @"8", @"9", @"0", @"-", @"="],
        @[@"Tab", @"Q", @"W", @"E", @"R", @"T", @"Y", @"U", @"I", @"O", @"P", @"[", @"]", @"\\"],
        @[@"CapsLock", @"A", @"S", @"D", @"F", @"G", @"H", @"J", @"K", @"L", @";", @"'", @"Enter"],
        @[@"Shift", @"Z", @"X", @"C", @"V", @"B", @"N", @"M", @",", @".", @"/", @"ShiftRight"],
        @[@"Ctrl", @"Alt", @"Space", @"CtrlRight", @"AltRight", @"键盘"],
        @[@"Insert", @"Delete", @"Home", @"End", @"PageUp", @"PageDown"],
        @[@"ArrowUp", @"ArrowDown", @"ArrowLeft", @"ArrowRight"],
        @[@"MouseLeft", @"MouseRight", @"MouseMiddle"],
    ];
    UIScrollView *scroll = [[UIScrollView alloc] init];
    scroll.translatesAutoresizingMaskIntoConstraints = NO;
    scroll.alwaysBounceVertical = YES;
    [self.view addSubview:scroll];
    UIStackView *stack = [[UIStackView alloc] init];
    stack.axis = UILayoutConstraintAxisVertical;
    stack.spacing = 7.0;
    stack.translatesAutoresizingMaskIntoConstraints = NO;
    [scroll addSubview:stack];
    for (NSArray<NSString *> *row in rows) {
        UIStackView *line = [[UIStackView alloc] init];
        line.axis = UILayoutConstraintAxisHorizontal;
        line.spacing = 6.0;
        line.distribution = UIStackViewDistributionFillEqually;
        line.translatesAutoresizingMaskIntoConstraints = NO;
        for (NSString *name in row) {
            UIButton *key = [UIButton buttonWithType:UIButtonTypeSystem];
            [key setTitle:name forState:UIControlStateNormal];
            [key setTitleColor:NCLRColor(0.95, 0.95, 0.95, 1.0) forState:UIControlStateNormal];
            key.titleLabel.font = [UIFont monospacedSystemFontOfSize:13.0 weight:UIFontWeightSemibold];
            key.titleLabel.adjustsFontSizeToFitWidth = YES;
            key.titleLabel.minimumScaleFactor = 0.6;
            key.backgroundColor = NCLRRaisedSurface();
            key.layer.cornerRadius = 8.0;
            [key.heightAnchor constraintEqualToConstant:44.0].active = YES;
            [key addTarget:self action:@selector(pick:) forControlEvents:UIControlEventTouchUpInside];
            [line addArrangedSubview:key];
        }
        [stack addArrangedSubview:line];
    }
    [NSLayoutConstraint activateConstraints:@[
        [scroll.leadingAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.leadingAnchor constant:12.0],
        [scroll.trailingAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.trailingAnchor constant:-12.0],
        [scroll.topAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.topAnchor constant:14.0],
        [scroll.bottomAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.bottomAnchor constant:-12.0],
        [stack.leadingAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.leadingAnchor],
        [stack.trailingAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.trailingAnchor],
        [stack.topAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.topAnchor],
        [stack.bottomAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.bottomAnchor],
        [stack.widthAnchor constraintEqualToAnchor:scroll.frameLayoutGuide.widthAnchor],
    ]];
}

- (void)pick:(UIButton *)sender {
    NSString *key = [sender titleForState:UIControlStateNormal];
    if (self.onPick != nil) self.onPick(key);
    [self dismissViewControllerAnimated:YES completion:nil];
}

- (void)close {
    [self dismissViewControllerAnimated:YES completion:nil];
}
@end

@interface NCLRKeymapController : NCLRPageController <UIDocumentPickerDelegate>
@property (nonatomic, strong) UISlider *sizeSlider;
@property (nonatomic, strong) UILabel *sizeValue;
@property (nonatomic, strong) UIButton *menuToggle;
@property (nonatomic, strong) UIStackView *sizeRow;
@property (nonatomic, strong) UISegmentedControl *sizePresetControl;
@property (nonatomic, strong) UISlider *opacitySlider;
@property (nonatomic, strong) UILabel *opacityValue;
@property (nonatomic, strong) UISegmentedControl *modeControl;
@property (nonatomic, strong) UISwitch *dynamicSwitch;
@property (nonatomic, strong) UISegmentedControl *presetControl;
@property (nonatomic, strong) UISegmentedControl *styleControl;
@property (nonatomic, strong) UISwitch *leftHandedSwitch;
@property (nonatomic, strong) UISwitch *virtualMouseSwitch;
@property (nonatomic, strong) UISwitch *joystickSprintSwitch;
@property (nonatomic, strong) UISlider *sensitivitySlider;
@property (nonatomic, strong) UILabel *sensitivityValue;
@property (nonatomic, strong) UISlider *deadzoneSlider;
@property (nonatomic, strong) UILabel *deadzoneValue;
@property (nonatomic, strong) UISwitch *sprintButtonSwitch;
@property (nonatomic, strong) UISwitch *iconLabelsSwitch;
@property (nonatomic, strong) NSMutableDictionary<NSString *, UISwitch *> *visibilitySwitches;
@property (nonatomic, strong) NSMutableArray<UIButton *> *keyButtons;
@property (nonatomic, strong) UIView *preview;
@property (nonatomic, strong) UIView *grid;
@property (nonatomic, strong) UIView *selection;
@property (nonatomic, strong) UIView *resizeHandle;
@property (nonatomic, strong) NSMutableDictionary<NSString *, UIButton *> *previewButtons;
@property (nonatomic, copy) NSString *selectedKey;
@property (nonatomic, assign) CGPoint dragStartCenter;
@property (nonatomic, strong) NSLayoutConstraint *previewHeight;
@property (nonatomic, strong) UIView *previewCard;
@property (nonatomic, strong) UIButton *canvasClose;
@property (nonatomic, strong) UIButton *undoTool;
@property (nonatomic, strong) UIButton *redoTool;
@property (nonatomic, strong) UIButton *gridTool;
@property (nonatomic, strong) UIView *touchSettings;
@property (nonatomic, strong) UIStackView *editorWorkspace;
@property (nonatomic, strong) UIView *editorInspector;
@property (nonatomic, strong) NSLayoutConstraint *inspectorWidth;
@property (nonatomic, strong) UILabel *canvasStatus;
@property (nonatomic, assign) BOOL canvasFullscreen;
@property (nonatomic, strong) NSMutableArray<NSDictionary *> *undoStack;
@property (nonatomic, strong) NSMutableArray<NSDictionary *> *redoStack;
@property (nonatomic, strong) NSDictionary *gestureStartPositions;
@property (nonatomic, strong) UILabel *keyEditTitle;
@property (nonatomic, strong) UISlider *keySizeSlider;
@property (nonatomic, strong) UISlider *keyWidthSlider;
@property (nonatomic, strong) UISegmentedControl *triggerControl;
@property (nonatomic, strong) UISwitch *swipeThroughSwitch;
@property (nonatomic, strong) UIButton *deleteKeyButton;
@property (nonatomic, strong) UISegmentedControl *layoutScreenControl;
@property (nonatomic, strong) UISlider *keyXSlider;
@property (nonatomic, strong) UISlider *keyYSlider;
@property (nonatomic, strong) UILabel *keyCoordinates;
@property (nonatomic, strong) UILabel *keySizeValue;
@property (nonatomic, strong) UILabel *keyWidthValue;
@property (nonatomic, strong) UISwitch *keyVisibleSwitch;
@end

@interface NCLRSettingsController : NCLRPageController
@property (nonatomic, strong) UISlider *gyroSlider;
@property (nonatomic, strong) UISwitch *gyroInvertXSwitch;
@property (nonatomic, strong) UISwitch *gyroInvertYSwitch;
@property (nonatomic, strong) UISwitch *mouseInvertXSwitch;
@property (nonatomic, strong) UISwitch *mouseInvertYSwitch;
@property (nonatomic, strong) UISwitch *mouseSwapAxesSwitch;
@property (nonatomic, strong) UISlider *mouseSensitivitySlider;
@property (nonatomic, strong) UILabel *mouseSensitivityValue;
@property (nonatomic, strong) UILabel *gyroValue;
@property (nonatomic, strong) UILabel *downloadConcurrencyValue;
@property (nonatomic, strong) UILabel *wasmMemoryValue;
@end

@implementation NCLRSettingsController
- (void)viewDidLoad {
    [super viewDidLoad];
    [self setupPage];
    [self.stack addArrangedSubview:[self headerWithTitle:@"设置" subtitle:@"外观、输入、下载与内存"
                                             actionTitle:nil action:nil]];

    UIView *theme = [self card];
    UILabel *themeTitle = [self eyebrow:@"外观"];
    UILabel *themeText = [self label:@"选择启动器的跟随系统、深色或浅色配色，设置会保存。"
                                size:12.0 weight:UIFontWeightRegular
                               color:NCLRColor(0.70, 0.70, 0.70, 1.0)];
    UISegmentedControl *themeControl = [[UISegmentedControl alloc]
        initWithItems:@[@"跟随系统", @"深色", @"浅色"]];
    themeControl.selectedSegmentIndex = NCLRThemeModeValue;
    [themeControl addTarget:self action:@selector(themeChanged:) forControlEvents:UIControlEventValueChanged];
    UIStackView *themeStack = [[UIStackView alloc] initWithArrangedSubviews:@[themeTitle, themeText, themeControl]];
    themeStack.axis = UILayoutConstraintAxisVertical;
    themeStack.spacing = 8.0;
    themeStack.translatesAutoresizingMaskIntoConstraints = NO;
    [theme addSubview:themeStack];
    [NSLayoutConstraint activateConstraints:@[
        [themeStack.leadingAnchor constraintEqualToAnchor:theme.leadingAnchor constant:16.0],
        [themeStack.trailingAnchor constraintEqualToAnchor:theme.trailingAnchor constant:-16.0],
        [themeStack.topAnchor constraintEqualToAnchor:theme.topAnchor constant:14.0],
        [themeStack.bottomAnchor constraintEqualToAnchor:theme.bottomAnchor constant:-14.0],
    ]];
    [self.stack addArrangedSubview:theme];

    UIView *downloads = [self card];
    UILabel *downloadsTitle = [self eyebrow:@"资源下载"];
    NSInteger savedConcurrency = NCLRResourceDownloadConcurrency();
    UILabel *concurrencyValue = [self label:[NSString stringWithFormat:@"%ld 路", (long)savedConcurrency]
                                       size:12.0 weight:UIFontWeightSemibold
                                      color:NCLRAccent()];
    self.downloadConcurrencyValue = concurrencyValue;
    concurrencyValue.textAlignment = NSTextAlignmentRight;
    UIStackView *concurrencyHeader = [[UIStackView alloc] initWithArrangedSubviews:@[downloadsTitle, concurrencyValue]];
    concurrencyHeader.axis = UILayoutConstraintAxisHorizontal;
    concurrencyHeader.alignment = UIStackViewAlignmentCenter;
    concurrencyHeader.translatesAutoresizingMaskIntoConstraints = NO;
    UISlider *concurrencySlider = [[UISlider alloc] init];
    concurrencySlider.minimumValue = 1.0;
    concurrencySlider.maximumValue = 64.0;
    concurrencySlider.value = (float)savedConcurrency;
    concurrencySlider.minimumTrackTintColor = NCLRAccent();
    concurrencySlider.translatesAutoresizingMaskIntoConstraints = NO;
    concurrencySlider.accessibilityLabel = @"资源下载并发数";
    concurrencySlider.accessibilityValue = [NSString stringWithFormat:@"%ld", (long)savedConcurrency];
    [concurrencySlider addTarget:self action:@selector(downloadConcurrencyChanged:)
                forControlEvents:UIControlEventValueChanged];
    UILabel *concurrencyHint = [self label:@"同时下载 1–64 个资源文件，默认 4 路。修改后于下一次资源下载生效。"
                                      size:11.0 weight:UIFontWeightRegular
                                     color:NCLRColor(0.58, 0.58, 0.58, 1.0)];
    UIStackView *downloadsStack = [[UIStackView alloc] initWithArrangedSubviews:
        @[concurrencyHeader, concurrencySlider, concurrencyHint]];
    downloadsStack.axis = UILayoutConstraintAxisVertical;
    downloadsStack.spacing = 7.0;
    downloadsStack.translatesAutoresizingMaskIntoConstraints = NO;
    [downloads addSubview:downloadsStack];
    [NSLayoutConstraint activateConstraints:@[
        [downloadsStack.leadingAnchor constraintEqualToAnchor:downloads.leadingAnchor constant:16.0],
        [downloadsStack.trailingAnchor constraintEqualToAnchor:downloads.trailingAnchor constant:-16.0],
        [downloadsStack.topAnchor constraintEqualToAnchor:downloads.topAnchor constant:14.0],
        [downloadsStack.bottomAnchor constraintEqualToAnchor:downloads.bottomAnchor constant:-14.0],
    ]];
    [self.stack addArrangedSubview:downloads];

    UIView *wasmMemory = [self card];
    UILabel *wasmMemoryTitle = [self eyebrow:@"WASM 模组内存"];
    NSInteger savedWasmMib = NCLRWasmMemoryMib();
    UILabel *wasmMemoryValue = [self label:[NSString stringWithFormat:@"%ld MB", (long)savedWasmMib]
                                       size:12.0 weight:UIFontWeightSemibold
                                      color:NCLRAccent()];
    self.wasmMemoryValue = wasmMemoryValue;
    wasmMemoryValue.textAlignment = NSTextAlignmentRight;
    UIStackView *wasmMemoryHeader = [[UIStackView alloc] initWithArrangedSubviews:@[wasmMemoryTitle, wasmMemoryValue]];
    wasmMemoryHeader.axis = UILayoutConstraintAxisHorizontal;
    wasmMemoryHeader.alignment = UIStackViewAlignmentCenter;
    wasmMemoryHeader.translatesAutoresizingMaskIntoConstraints = NO;
    UISlider *wasmMemorySlider = [[UISlider alloc] init];
    wasmMemorySlider.minimumValue = (float)kNCLRWasmMemoryMinimumMib;
    wasmMemorySlider.maximumValue = (float)kNCLRWasmMemoryMaximumMib;
    wasmMemorySlider.value = (float)savedWasmMib;
    wasmMemorySlider.minimumTrackTintColor = NCLRAccent();
    wasmMemorySlider.translatesAutoresizingMaskIntoConstraints = NO;
    wasmMemorySlider.accessibilityLabel = @"WASM 模组内存上限";
    wasmMemorySlider.accessibilityValue = [NSString stringWithFormat:@"%ld MB", (long)savedWasmMib];
    [wasmMemorySlider addTarget:self action:@selector(wasmMemoryChanged:)
               forControlEvents:UIControlEventValueChanged];
    UILabel *wasmMemoryHint = [self label:@"wasm 模组共享的线性内存上限，默认 1024 MB，按 256 MB 调节。设备内存紧张或加载 wasm 模组闪退时调低；调高只放宽上限，不会预占内存。下次启动游戏生效。"
                                     size:11.0 weight:UIFontWeightRegular
                                    color:NCLRColor(0.58, 0.58, 0.58, 1.0)];
    UIStackView *wasmMemoryStack = [[UIStackView alloc] initWithArrangedSubviews:
        @[wasmMemoryHeader, wasmMemorySlider, wasmMemoryHint]];
    wasmMemoryStack.axis = UILayoutConstraintAxisVertical;
    wasmMemoryStack.spacing = 7.0;
    wasmMemoryStack.translatesAutoresizingMaskIntoConstraints = NO;
    [wasmMemory addSubview:wasmMemoryStack];
    [NSLayoutConstraint activateConstraints:@[
        [wasmMemoryStack.leadingAnchor constraintEqualToAnchor:wasmMemory.leadingAnchor constant:16.0],
        [wasmMemoryStack.trailingAnchor constraintEqualToAnchor:wasmMemory.trailingAnchor constant:-16.0],
        [wasmMemoryStack.topAnchor constraintEqualToAnchor:wasmMemory.topAnchor constant:14.0],
        [wasmMemoryStack.bottomAnchor constraintEqualToAnchor:wasmMemory.bottomAnchor constant:-14.0],
    ]];
    [self.stack addArrangedSubview:wasmMemory];

    UIView *motion = [self card];
    UILabel *motionTitle = [self eyebrow:@"界面动效"];
    UILabel *motionText = [self label:@"开启后，切换页面时使用动态高斯模糊过渡；关闭后保留轻量滑动动画，以降低图形渲染开销。"
                                 size:12.0 weight:UIFontWeightRegular
                                color:NCLRColor(0.70, 0.70, 0.70, 1.0)];
    UISwitch *motionSwitch = [[UISwitch alloc] init];
    motionSwitch.on = NCLRPageTransitionBlurEnabled();
    motionSwitch.onTintColor = NCLRAccent();
    motionSwitch.accessibilityLabel = @"页面切换模糊效果";
    [motionSwitch addTarget:self action:@selector(pageBlurChanged:)
            forControlEvents:UIControlEventValueChanged];
    UIStackView *motionRow = [[UIStackView alloc] initWithArrangedSubviews:@[motionTitle, motionText]];
    motionRow.axis = UILayoutConstraintAxisVertical;
    motionRow.spacing = 6.0;
    motionRow.translatesAutoresizingMaskIntoConstraints = NO;
    UIView *motionContent = [[UIView alloc] init];
    motionContent.translatesAutoresizingMaskIntoConstraints = NO;
    [motionContent addSubview:motionRow];
    [motionContent addSubview:motionSwitch];
    motionSwitch.translatesAutoresizingMaskIntoConstraints = NO;
    [NSLayoutConstraint activateConstraints:@[
        [motionRow.leadingAnchor constraintEqualToAnchor:motionContent.leadingAnchor],
        [motionRow.trailingAnchor constraintEqualToAnchor:motionSwitch.leadingAnchor constant:-14.0],
        [motionRow.topAnchor constraintEqualToAnchor:motionContent.topAnchor],
        [motionRow.bottomAnchor constraintEqualToAnchor:motionContent.bottomAnchor],
        [motionSwitch.trailingAnchor constraintEqualToAnchor:motionContent.trailingAnchor],
        [motionSwitch.centerYAnchor constraintEqualToAnchor:motionContent.centerYAnchor],
    ]];
    UIStackView *motionStack = [[UIStackView alloc] initWithArrangedSubviews:@[motionContent]];
    motionStack.axis = UILayoutConstraintAxisVertical;
    motionStack.translatesAutoresizingMaskIntoConstraints = NO;
    [motion addSubview:motionStack];
    [NSLayoutConstraint activateConstraints:@[
        [motionStack.leadingAnchor constraintEqualToAnchor:motion.leadingAnchor constant:16.0],
        [motionStack.trailingAnchor constraintEqualToAnchor:motion.trailingAnchor constant:-16.0],
        [motionStack.topAnchor constraintEqualToAnchor:motion.topAnchor constant:14.0],
        [motionStack.bottomAnchor constraintEqualToAnchor:motion.bottomAnchor constant:-14.0],
    ]];
    [self.stack addArrangedSubview:motion];

    [self.stack addArrangedSubview:[self gyroCard]];
    [self.stack addArrangedSubview:[self mouseCard]];

    UIView *about = [self card];
    UILabel *aboutTitle = [self eyebrow:@"关于"];
    NSString *bundleVersion = [NSBundle mainBundle].infoDictionary[@"NCLRVersionName"] ?: @"V1.0.0";
    UILabel *aboutText = [self label:[NSString stringWithFormat:@"NCLR Launcher · %@\n作者 ZRXMAXLNX、可心\nMinecraft 是 Mojang / Microsoft 的产品；本项目不是官方产品。", bundleVersion]
                                  size:11.0 weight:UIFontWeightRegular
                                 color:NCLRColor(0.65, 0.65, 0.65, 1.0)];
    UIStackView *aboutStack = [[UIStackView alloc] initWithArrangedSubviews:@[aboutTitle, aboutText]];
    aboutStack.axis = UILayoutConstraintAxisVertical;
    aboutStack.spacing = 6.0;
    aboutStack.translatesAutoresizingMaskIntoConstraints = NO;
    [about addSubview:aboutStack];
    [NSLayoutConstraint activateConstraints:@[
        [aboutStack.leadingAnchor constraintEqualToAnchor:about.leadingAnchor constant:16.0],
        [aboutStack.trailingAnchor constraintEqualToAnchor:about.trailingAnchor constant:-16.0],
        [aboutStack.topAnchor constraintEqualToAnchor:about.topAnchor constant:14.0],
        [aboutStack.bottomAnchor constraintEqualToAnchor:about.bottomAnchor constant:-14.0],
    ]];
    [self.stack addArrangedSubview:about];

    UIButton *clear = [self button:@"清除本地启动器数据" action:@selector(clearData) primary:NO];
    clear.backgroundColor = [UIColor colorWithRed:0.75 green:0.12 blue:0.12 alpha:0.10];
    [clear setTitleColor:[UIColor colorWithRed:0.75 green:0.12 blue:0.12 alpha:1.0]
                forState:UIControlStateNormal];
    [self.stack addArrangedSubview:clear];
}

- (UIView *)gyroCard {
    UIView *card = [self card];
    UILabel *title = [self label:@"陀螺仪视角" size:15 weight:UIFontWeightSemibold
                            color:NCLRColor(0.94, 0.94, 0.94, 1)];
    UIImageView *icon = [[UIImageView alloc] initWithImage:[UIImage systemImageNamed:@"gyroscope"]];
    icon.tintColor = NCLRAccent();
    icon.contentMode = UIViewContentModeScaleAspectFit;
    UISwitch *enabled = [[UISwitch alloc] init];
    enabled.onTintColor = NCLRAccent();
    enabled.on = NCLRInputPreferences.shared.gyroEnabled;
    enabled.accessibilityLabel = @"启用陀螺仪视角";
    [enabled addTarget:self action:@selector(gyroToggled:) forControlEvents:UIControlEventValueChanged];
    UIView *spacer = [UIView new];
    UIStackView *header = [[UIStackView alloc] initWithArrangedSubviews:@[icon, title, spacer, enabled]];
    header.alignment = UIStackViewAlignmentCenter;
    header.spacing = 10;
    self.gyroSlider = [[UISlider alloc] init];
    self.gyroSlider.minimumValue = 0.25;
    self.gyroSlider.maximumValue = 2.5;
    self.gyroSlider.value = NCLRInputPreferences.shared.gyroSensitivity;
    self.gyroSlider.enabled = enabled.on;
    self.gyroSlider.minimumTrackTintColor = NCLRAccent();
    self.gyroSlider.accessibilityLabel = @"陀螺仪灵敏度";
    [self.gyroSlider addTarget:self action:@selector(gyroSensitivityChanged:) forControlEvents:UIControlEventValueChanged];
    UILabel *caption = [self label:@"灵敏度" size:12 weight:UIFontWeightMedium color:NCLRColor(0.76,0.76,0.76,1)];
    self.gyroValue = [self label:[NSString stringWithFormat:@"%.2f×", self.gyroSlider.value]
                           size:12 weight:UIFontWeightSemibold color:NCLRAccent()];
    self.gyroValue.font = [UIFont monospacedDigitSystemFontOfSize:12 weight:UIFontWeightSemibold];
    UIStackView *row = [[UIStackView alloc] initWithArrangedSubviews:@[caption, self.gyroSlider, self.gyroValue]];
    row.alignment = UIStackViewAlignmentCenter;
    row.spacing = 10;
    self.gyroInvertXSwitch = [self gyroAxisSwitch:NCLRInputPreferences.shared.gyroInvertX
                                          label:@"反转 X 轴（左右）" enabled:enabled.on];
    self.gyroInvertYSwitch = [self gyroAxisSwitch:NCLRInputPreferences.shared.gyroInvertY
                                          label:@"反转 Y 轴（上下）" enabled:enabled.on];
    UIStackView *invertXRow = [self gyroAxisRow:self.gyroInvertXSwitch];
    UIStackView *invertYRow = [self gyroAxisRow:self.gyroInvertYSwitch];
    UIStackView *content = [[UIStackView alloc] initWithArrangedSubviews:@[header, row, invertXRow, invertYRow]];
    content.axis = UILayoutConstraintAxisVertical;
    content.spacing = 5;
    content.translatesAutoresizingMaskIntoConstraints = NO;
    [card addSubview:content];
    [NSLayoutConstraint activateConstraints:@[
        [icon.widthAnchor constraintEqualToConstant:22],
        [icon.heightAnchor constraintEqualToConstant:22],
        [self.gyroValue.widthAnchor constraintEqualToConstant:42],
        [content.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:14],
        [content.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-14],
        [content.topAnchor constraintEqualToAnchor:card.topAnchor constant:10],
        [content.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-10],
    ]];
    CMMotionManager *motion = [CMMotionManager new];
    if (!motion.gyroAvailable) {
        enabled.enabled = NO;
        self.gyroSlider.enabled = NO;
        self.gyroInvertXSwitch.enabled = NO;
        self.gyroInvertYSwitch.enabled = NO;
        title.text = @"此设备不支持陀螺仪";
    }
    return card;
}

- (UISwitch *)gyroAxisSwitch:(BOOL)on label:(NSString *)label enabled:(BOOL)enabled {
    UISwitch *toggle = [[UISwitch alloc] init];
    toggle.on = on;
    toggle.enabled = enabled;
    toggle.onTintColor = NCLRAccent();
    toggle.accessibilityLabel = label;
    [toggle addTarget:self action:@selector(gyroAxesChanged) forControlEvents:UIControlEventValueChanged];
    return toggle;
}

- (UIStackView *)gyroAxisRow:(UISwitch *)toggle {
    UILabel *label = [self label:toggle.accessibilityLabel size:12 weight:UIFontWeightMedium
                            color:NCLRColor(0.76, 0.76, 0.76, 1)];
    label.isAccessibilityElement = NO;
    UIStackView *row = [[UIStackView alloc] initWithArrangedSubviews:@[label, [UIView new], toggle]];
    row.alignment = UIStackViewAlignmentCenter;
    row.spacing = 10;
    return row;
}

- (void)gyroAxesChanged {
    NCLRInputPreferences *input = NCLRInputPreferences.shared;
    input.gyroInvertX = self.gyroInvertXSwitch.on;
    input.gyroInvertY = self.gyroInvertYSwitch.on;
    [input save];
}

- (UIView *)mouseCard {
    UIView *card = [self card];
    UILabel *title = [self label:@"外接鼠标" size:15 weight:UIFontWeightSemibold
                            color:NCLRColor(0.94, 0.94, 0.94, 1)];
    UIImageView *icon = [[UIImageView alloc] initWithImage:[UIImage systemImageNamed:@"computermouse"]];
    icon.tintColor = NCLRAccent();
    icon.contentMode = UIViewContentModeScaleAspectFit;
    UIView *spacer = [UIView new];
    UIStackView *header = [[UIStackView alloc] initWithArrangedSubviews:@[icon, title, spacer]];
    header.alignment = UIStackViewAlignmentCenter;
    header.spacing = 10;
    UILabel *hint = [self label:@"键鼠接入时触控键自动隐藏。视角方向不合适时在这里校正，设置会保存。"
                            size:11 weight:UIFontWeightRegular
                           color:NCLRColor(0.66, 0.66, 0.66, 1)];
    hint.numberOfLines = 0;
    self.mouseSensitivitySlider = [[UISlider alloc] init];
    self.mouseSensitivitySlider.minimumValue = 0.5;
    self.mouseSensitivitySlider.maximumValue = 5.0;
    self.mouseSensitivitySlider.value = NCLRInputPreferences.shared.mouseSensitivity;
    self.mouseSensitivitySlider.minimumTrackTintColor = NCLRAccent();
    self.mouseSensitivitySlider.accessibilityLabel = @"鼠标灵敏度";
    [self.mouseSensitivitySlider addTarget:self
                                    action:@selector(mouseSensitivityChanged:)
                          forControlEvents:UIControlEventValueChanged];
    UILabel *sensCaption = [self label:@"灵敏度" size:12 weight:UIFontWeightMedium
                                color:NCLRColor(0.76, 0.76, 0.76, 1)];
    self.mouseSensitivityValue = [self label:[NSString stringWithFormat:@"%.2f×", self.mouseSensitivitySlider.value]
                                        size:12 weight:UIFontWeightSemibold color:NCLRAccent()];
    self.mouseSensitivityValue.font = [UIFont monospacedDigitSystemFontOfSize:12 weight:UIFontWeightSemibold];
    UIStackView *sensRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[sensCaption, self.mouseSensitivitySlider, self.mouseSensitivityValue]];
    sensRow.alignment = UIStackViewAlignmentCenter;
    sensRow.spacing = 10;
    self.mouseInvertXSwitch = [self mouseAxisSwitch:NCLRInputPreferences.shared.mouseInvertX
                                             label:@"反转 X 轴（左右）"];
    self.mouseInvertYSwitch = [self mouseAxisSwitch:NCLRInputPreferences.shared.mouseInvertY
                                             label:@"反转 Y 轴（上下）"];
    self.mouseSwapAxesSwitch = [self mouseAxisSwitch:NCLRInputPreferences.shared.mouseSwapAxes
                                              label:@"交换 X / Y 轴"];
    UIStackView *content = [[UIStackView alloc] initWithArrangedSubviews:@[
        header,
        hint,
        sensRow,
        [self mouseAxisRow:self.mouseInvertXSwitch],
        [self mouseAxisRow:self.mouseInvertYSwitch],
        [self mouseAxisRow:self.mouseSwapAxesSwitch],
    ]];
    content.axis = UILayoutConstraintAxisVertical;
    content.spacing = 5;
    content.translatesAutoresizingMaskIntoConstraints = NO;
    [card addSubview:content];
    [NSLayoutConstraint activateConstraints:@[
        [icon.widthAnchor constraintEqualToConstant:22],
        [icon.heightAnchor constraintEqualToConstant:22],
        [self.mouseSensitivityValue.widthAnchor constraintEqualToConstant:46],
        [content.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:14],
        [content.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-14],
        [content.topAnchor constraintEqualToAnchor:card.topAnchor constant:10],
        [content.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-10],
    ]];
    return card;
}

- (UISwitch *)mouseAxisSwitch:(BOOL)on label:(NSString *)label {
    UISwitch *toggle = [[UISwitch alloc] init];
    toggle.on = on;
    toggle.onTintColor = NCLRAccent();
    toggle.accessibilityLabel = label;
    [toggle addTarget:self action:@selector(mouseAxesChanged) forControlEvents:UIControlEventValueChanged];
    return toggle;
}

- (UIStackView *)mouseAxisRow:(UISwitch *)toggle {
    UILabel *label = [self label:toggle.accessibilityLabel size:12 weight:UIFontWeightMedium
                            color:NCLRColor(0.76, 0.76, 0.76, 1)];
    label.isAccessibilityElement = NO;
    UIStackView *row = [[UIStackView alloc] initWithArrangedSubviews:@[label, [UIView new], toggle]];
    row.alignment = UIStackViewAlignmentCenter;
    row.spacing = 10;
    return row;
}

- (void)mouseAxesChanged {
    NCLRInputPreferences *input = NCLRInputPreferences.shared;
    input.mouseInvertX = self.mouseInvertXSwitch.on;
    input.mouseInvertY = self.mouseInvertYSwitch.on;
    input.mouseSwapAxes = self.mouseSwapAxesSwitch.on;
    [input save];
}

- (void)mouseSensitivityChanged:(UISlider *)sender {
    self.mouseSensitivityValue.text = [NSString stringWithFormat:@"%.2f×", sender.value];
    NCLRInputPreferences.shared.mouseSensitivity = sender.value;
    [NCLRInputPreferences.shared save];
}

- (void)gyroToggled:(UISwitch *)sender {
    NCLRInputPreferences.shared.gyroEnabled = sender.on;
    self.gyroSlider.enabled = sender.on;
    self.gyroInvertXSwitch.enabled = sender.on;
    self.gyroInvertYSwitch.enabled = sender.on;
    [NCLRInputPreferences.shared save];
}

- (void)gyroSensitivityChanged:(UISlider *)sender {
    self.gyroValue.text = [NSString stringWithFormat:@"%.2f×", sender.value];
    NCLRInputPreferences.shared.gyroSensitivity = sender.value;
    [NCLRInputPreferences.shared save];
}

- (void)pageBlurChanged:(UISwitch *)sender {
    [[NSUserDefaults standardUserDefaults] setBool:sender.isOn
                                               forKey:kNCLRPageTransitionBlurKey];
    [[NSNotificationCenter defaultCenter]
        postNotificationName:NCLRPageTransitionBlurPreferenceChangedNotification
                      object:nil];
}

- (void)downloadConcurrencyChanged:(UISlider *)sender {
    NSInteger value = (NSInteger)lroundf(sender.value);
    sender.value = (float)value;
    [[NSUserDefaults standardUserDefaults] setInteger:value forKey:kNCLRResourceConcurrencyKey];
    sender.accessibilityValue = [NSString stringWithFormat:@"%ld", (long)value];
    self.downloadConcurrencyValue.text = [NSString stringWithFormat:@"%ld 路", (long)value];
}

- (void)wasmMemoryChanged:(UISlider *)sender {
    NSInteger value = (NSInteger)lroundf(sender.value / (float)kNCLRWasmMemoryStepMib) * kNCLRWasmMemoryStepMib;
    value = MAX(kNCLRWasmMemoryMinimumMib, MIN(kNCLRWasmMemoryMaximumMib, value));
    sender.value = (float)value;
    [[NSUserDefaults standardUserDefaults] setInteger:value forKey:kNCLRWasmMemoryMibKey];
    NCLRWriteWasmMemoryCap(value);
    sender.accessibilityValue = [NSString stringWithFormat:@"%ld MB", (long)value];
    self.wasmMemoryValue.text = [NSString stringWithFormat:@"%ld MB", (long)value];
}

- (void)themeChanged:(UISegmentedControl *)control {
    UIWindow *window = self.view.window;
    NCLRThemeSet((NCLRThemeMode)control.selectedSegmentIndex, window.traitCollection);
    window.overrideUserInterfaceStyle = NCLRThemeOverrideStyle();
    NCLRThemeResolveFromTraitCollection(window.traitCollection);
    Class rootClass = NSClassFromString(@"NCLRRootController");
    if (rootClass != Nil) {
        NSInteger page = [[window.rootViewController valueForKey:@"page"] integerValue];
        id root = [[rootClass alloc] init];
        [root setValue:@(page) forKey:@"initialPage"];
        window.rootViewController = root;
    }
}

- (void)clearData {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"清除本地数据"
                                                                   message:@"会删除启动器配置、版本配置和模组文件，且不可恢复。"
                                                            preferredStyle:UIAlertControllerStyleActionSheet];
    [alert addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    [alert addAction:[UIAlertAction actionWithTitle:@"清除" style:UIAlertActionStyleDestructive
        handler:^(UIAlertAction *action) {
            [[NSFileManager defaultManager] removeItemAtPath:NCLRStore.shared.configPath error:nil];
            [[NSFileManager defaultManager] removeItemAtPath:NCLRStore.shared.modsDirectory error:nil];
            [[NSFileManager defaultManager] removeItemAtPath:NCLRStore.shared.versionsDirectory error:nil];
            [NCLRStore.shared.versions removeAllObjects];
            [NCLRStore.shared.mods removeAllObjects];
            [NCLRStore.shared save];
            if (self.onDataChanged) self.onDataChanged();
        }]];
    alert.popoverPresentationController.sourceView = self.view;
    alert.popoverPresentationController.sourceRect = CGRectMake(CGRectGetMidX(self.view.bounds),
                                                                 CGRectGetMidY(self.view.bounds), 1, 1);
    [self presentViewController:alert animated:YES completion:nil];
}
@end

@interface NCLRKeyCanvas : UIView
@property (nonatomic, copy) void (^layoutKeys)(void);
@end

@implementation NCLRKeyCanvas
- (void)layoutSubviews {
    [super layoutSubviews];
    if (self.layoutKeys) self.layoutKeys();
}
@end

@interface NCLRGridOverlay : UIView
@end
@implementation NCLRGridOverlay
- (void)drawRect:(CGRect)rect {
    CGContextRef ctx = UIGraphicsGetCurrentContext();
    CGContextSetStrokeColorWithColor(ctx, [NCLRBorder() colorWithAlphaComponent:0.55].CGColor);
    CGContextSetLineWidth(ctx, 0.5);
    for (NSInteger i = 1; i < 10; i++) {
        CGFloat x = CGRectGetWidth(rect) * i / 10.0;
        CGFloat y = CGRectGetHeight(rect) * i / 10.0;
        CGContextMoveToPoint(ctx, x, 0); CGContextAddLineToPoint(ctx, x, CGRectGetHeight(rect));
        CGContextMoveToPoint(ctx, 0, y); CGContextAddLineToPoint(ctx, CGRectGetWidth(rect), y);
    }
    CGContextStrokePath(ctx);
    CGContextSetStrokeColorWithColor(ctx, NCLRBorder().CGColor);
    CGContextMoveToPoint(ctx, CGRectGetMidX(rect), 0);
    CGContextAddLineToPoint(ctx, CGRectGetMidX(rect), CGRectGetHeight(rect));
    CGContextMoveToPoint(ctx, 0, CGRectGetMidY(rect));
    CGContextAddLineToPoint(ctx, CGRectGetWidth(rect), CGRectGetMidY(rect));
    CGContextStrokePath(ctx);
}
@end

@implementation NCLRKeymapController

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = NCLRColor(0.02, 0.02, 0.02, 1.0);
    self.scroll.delaysContentTouches = NO;
    self.scroll.canCancelContentTouches = YES;
    self.keyButtons = [NSMutableArray array];
    self.visibilitySwitches = [NSMutableDictionary dictionary];
    self.previewButtons = [NSMutableDictionary dictionary];
    self.undoStack = [NSMutableArray array];
    self.redoStack = [NSMutableArray array];
    [self setupPage];
    self.view.backgroundColor = NCLRCanvas();
    self.stack.spacing = 12;
    [self.stack addArrangedSubview:[self headerWithTitle:@"触控编辑"
                                                subtitle:@"拖动按键调整位置，接入键鼠时自动隐藏触控键"
                                             actionTitle:nil action:nil]];

    UIView *menu = [self card];
    self.menuToggle = [self button:@"触控设置  ▾" action:@selector(toggleMenu) primary:NO];
    self.menuToggle.contentHorizontalAlignment = UIControlContentHorizontalAlignmentLeft;
    self.menuToggle.titleLabel.font = [UIFont systemFontOfSize:14.0 weight:UIFontWeightSemibold];
    self.sizePresetControl = [[UISegmentedControl alloc] initWithItems:@[@"小", @"标准", @"大"]];
    CGFloat currentSize = NCLRKeymap.shared.buttonSize;
    self.sizePresetControl.selectedSegmentIndex = currentSize <= 0.88 ? 0 : (currentSize >= 1.12 ? 2 : 1);
    [self.sizePresetControl addTarget:self action:@selector(sizePresetChanged:)
                     forControlEvents:UIControlEventValueChanged];

    UILabel *sizeLabel = [self label:@"按键大小" size:12.0 weight:UIFontWeightSemibold
                               color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.sizeSlider = [[UISlider alloc] init];
    self.sizeSlider.translatesAutoresizingMaskIntoConstraints = NO;
    self.sizeSlider.minimumValue = 0.5f;
    self.sizeSlider.maximumValue = 2.5f;
    self.sizeSlider.value = NCLRKeymap.shared.buttonSize;
    self.sizeSlider.minimumTrackTintColor = NCLRColor(0.95, 0.95, 0.95, 1.0);
    [self.sizeSlider addTarget:self action:@selector(sizeChanged:)
              forControlEvents:UIControlEventValueChanged];
    self.sizeValue = [self label:[NSString stringWithFormat:@"%.2fx", NCLRKeymap.shared.buttonSize]
                            size:11.0 weight:UIFontWeightSemibold
                           color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    self.sizeValue.textAlignment = NSTextAlignmentRight;
    self.sizeRow = [[UIStackView alloc] initWithArrangedSubviews:@[sizeLabel, self.sizeSlider, self.sizeValue]];
    self.sizeRow.axis = UILayoutConstraintAxisHorizontal;
    self.sizeRow.spacing = 10.0;
    self.sizeRow.alignment = UIStackViewAlignmentCenter;
    self.sizeRow.translatesAutoresizingMaskIntoConstraints = NO;
    [self.sizeValue.widthAnchor constraintEqualToConstant:48.0].active = YES;

    UILabel *opacityLabel = [self label:@"按钮透明度" size:12.0 weight:UIFontWeightSemibold
                                  color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.opacitySlider = [[UISlider alloc] init];
    self.opacitySlider.translatesAutoresizingMaskIntoConstraints = NO;
    self.opacitySlider.minimumValue = 0.15f;
    self.opacitySlider.maximumValue = 1.0f;
    self.opacitySlider.value = NCLRKeymap.shared.opacity;
    self.opacitySlider.minimumTrackTintColor = NCLRColor(0.95, 0.95, 0.95, 1.0);
    [self.opacitySlider addTarget:self action:@selector(opacityChanged:)
                 forControlEvents:UIControlEventValueChanged];
    self.opacityValue = [self label:[NSString stringWithFormat:@"%.0f%%", NCLRKeymap.shared.opacity * 100.0]
                                size:11.0 weight:UIFontWeightSemibold
                               color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    self.opacityValue.textAlignment = NSTextAlignmentRight;
    UIStackView *opacityRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[opacityLabel, self.opacitySlider, self.opacityValue]];
    opacityRow.axis = UILayoutConstraintAxisHorizontal;
    opacityRow.spacing = 10.0;
    opacityRow.alignment = UIStackViewAlignmentCenter;
    opacityRow.translatesAutoresizingMaskIntoConstraints = NO;
    [self.opacityValue.widthAnchor constraintEqualToConstant:48.0].active = YES;

    self.modeControl = [[UISegmentedControl alloc] initWithItems:
        @[@"摇杆·准心", @"摇杆·触控", @"十字键·触控", @"十字键·准心"]];
    NSInteger modeIndex = [@[@"crosshair", @"tap", @"dpad"] indexOfObject:NCLRKeymap.shared.touchMode];
    if (modeIndex == 2 && NCLRKeymap.shared.splitControls) {
        modeIndex = 3;
    }
    self.modeControl.selectedSegmentIndex = modeIndex == NSNotFound ? 0 : modeIndex;
    [self.modeControl addTarget:self action:@selector(modeChanged:)
               forControlEvents:UIControlEventValueChanged];

    UILabel *dynamicLabel = [self label:@"动态摇杆" size:12.0 weight:UIFontWeightSemibold
                                  color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.dynamicSwitch = [[UISwitch alloc] init];
    self.dynamicSwitch.on = NCLRKeymap.shared.dynamicJoystick;
    [self.dynamicSwitch addTarget:self action:@selector(dynamicChanged:)
                 forControlEvents:UIControlEventValueChanged];
    UIView *dynamicSpacer = [[UIView alloc] init];
    UIStackView *dynamicRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[dynamicLabel, dynamicSpacer, self.dynamicSwitch]];
    dynamicRow.axis = UILayoutConstraintAxisHorizontal;
    dynamicRow.alignment = UIStackViewAlignmentCenter;
    UILabel *virtualLabel = [self label:@"虚拟鼠标（拖动）" size:12.0 weight:UIFontWeightSemibold
                                 color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.virtualMouseSwitch = [[UISwitch alloc] init];
    self.virtualMouseSwitch.on = NCLRKeymap.shared.virtualMouse;
    [self.virtualMouseSwitch addTarget:self action:@selector(virtualMouseChanged:)
                      forControlEvents:UIControlEventValueChanged];
    UIView *virtualSpacer = [[UIView alloc] init];
    UIStackView *virtualRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[virtualLabel, virtualSpacer, self.virtualMouseSwitch]];
    virtualRow.axis = UILayoutConstraintAxisHorizontal;
    virtualRow.alignment = UIStackViewAlignmentCenter;
    UILabel *leftLabel = [self label:@"左手模式" size:12.0 weight:UIFontWeightSemibold
                               color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.leftHandedSwitch = [[UISwitch alloc] init];
    self.leftHandedSwitch.on = NCLRKeymap.shared.leftHanded;
    [self.leftHandedSwitch addTarget:self action:@selector(leftHandedChanged:)
                    forControlEvents:UIControlEventValueChanged];
    UIView *leftSpacer = [[UIView alloc] init];
    UIStackView *leftRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[leftLabel, leftSpacer, self.leftHandedSwitch]];
    leftRow.axis = UILayoutConstraintAxisHorizontal;
    leftRow.alignment = UIStackViewAlignmentCenter;

    UILabel *sprintLabel = [self label:@"摇杆冲刺" size:12.0 weight:UIFontWeightSemibold
                                 color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.joystickSprintSwitch = [[UISwitch alloc] init];
    self.joystickSprintSwitch.on = NCLRKeymap.shared.joystickSprint;
    [self.joystickSprintSwitch addTarget:self action:@selector(joystickSprintChanged:)
                        forControlEvents:UIControlEventValueChanged];
    UIView *sprintSpacer = [[UIView alloc] init];
    UIStackView *sprintRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[sprintLabel, sprintSpacer, self.joystickSprintSwitch]];
    sprintRow.axis = UILayoutConstraintAxisHorizontal;
    sprintRow.alignment = UIStackViewAlignmentCenter;

    UILabel *sensitivityLabel = [self label:@"视角灵敏度" size:12.0 weight:UIFontWeightSemibold
                                      color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.sensitivitySlider = [[UISlider alloc] init];
    self.sensitivitySlider.minimumValue = 0.5f;
    self.sensitivitySlider.maximumValue = 2.0f;
    self.sensitivitySlider.value = NCLRKeymap.shared.sensitivity;
    self.sensitivitySlider.minimumTrackTintColor = NCLRColor(0.95, 0.95, 0.95, 1.0);
    [self.sensitivitySlider addTarget:self action:@selector(sensitivityChanged:)
                     forControlEvents:UIControlEventValueChanged];
    self.sensitivityValue = [self label:[NSString stringWithFormat:@"%.1fx", NCLRKeymap.shared.sensitivity]
                                  size:11.0 weight:UIFontWeightSemibold
                                 color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    self.sensitivityValue.textAlignment = NSTextAlignmentRight;
    UIStackView *sensitivityRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[sensitivityLabel, self.sensitivitySlider, self.sensitivityValue]];
    sensitivityRow.axis = UILayoutConstraintAxisHorizontal;
    sensitivityRow.spacing = 10.0;
    sensitivityRow.alignment = UIStackViewAlignmentCenter;
    [self.sensitivityValue.widthAnchor constraintEqualToConstant:44.0].active = YES;
    UILabel *deadzoneLabel = [self label:@"摇杆死区" size:12.0 weight:UIFontWeightSemibold
                                    color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.deadzoneSlider = [[UISlider alloc] init];
    self.deadzoneSlider.minimumValue = 0.05f;
    self.deadzoneSlider.maximumValue = 0.35f;
    self.deadzoneSlider.value = NCLRKeymap.shared.joystickDeadzone;
    self.deadzoneSlider.minimumTrackTintColor = NCLRColor(0.95, 0.95, 0.95, 1.0);
    [self.deadzoneSlider addTarget:self action:@selector(deadzoneChanged:)
                  forControlEvents:UIControlEventValueChanged];
    self.deadzoneValue = [self label:[NSString stringWithFormat:@"%.0f%%", NCLRKeymap.shared.joystickDeadzone * 100.0]
                                  size:11.0 weight:UIFontWeightSemibold
                                 color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    self.deadzoneValue.textAlignment = NSTextAlignmentRight;
    UIStackView *deadzoneRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[deadzoneLabel, self.deadzoneSlider, self.deadzoneValue]];
    deadzoneRow.axis = UILayoutConstraintAxisHorizontal;
    deadzoneRow.spacing = 10.0;
    deadzoneRow.alignment = UIStackViewAlignmentCenter;
    [self.deadzoneValue.widthAnchor constraintEqualToConstant:44.0].active = YES;

    UILabel *sprintButtonLabel = [self label:@"显示冲刺键" size:12.0 weight:UIFontWeightSemibold
                                        color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.sprintButtonSwitch = [[UISwitch alloc] init];
    self.sprintButtonSwitch.on = NCLRKeymap.shared.sprintButton;
    [self.sprintButtonSwitch addTarget:self action:@selector(sprintButtonChanged:)
                      forControlEvents:UIControlEventValueChanged];
    UIView *sprintButtonSpacer = [[UIView alloc] init];
    UIStackView *sprintButtonRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[sprintButtonLabel, sprintButtonSpacer, self.sprintButtonSwitch]];
    sprintButtonRow.axis = UILayoutConstraintAxisHorizontal;
    sprintButtonRow.alignment = UIStackViewAlignmentCenter;
    UILabel *iconLabelsLabel = [self label:@"图标标签" size:12.0 weight:UIFontWeightSemibold
                                     color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.iconLabelsSwitch = [[UISwitch alloc] init];
    self.iconLabelsSwitch.on = NCLRKeymap.shared.iconLabels;
    [self.iconLabelsSwitch addTarget:self action:@selector(iconLabelsChanged:)
                    forControlEvents:UIControlEventValueChanged];
    UIView *iconLabelsSpacer = [[UIView alloc] init];
    UIStackView *iconLabelsRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[iconLabelsLabel, iconLabelsSpacer, self.iconLabelsSwitch]];
    iconLabelsRow.axis = UILayoutConstraintAxisHorizontal;
    iconLabelsRow.alignment = UIStackViewAlignmentCenter;
    self.presetControl = [[UISegmentedControl alloc] initWithItems:@[@"FCL", @"经典", @"极简"]];
    self.presetControl.selectedSegmentIndex = 0;
    [self.presetControl addTarget:self action:@selector(presetChanged:)
                 forControlEvents:UIControlEventValueChanged];
    self.styleControl = [[UISegmentedControl alloc] initWithItems:@[@"圆盘", @"方框", @"极简"]];
    self.styleControl.selectedSegmentIndex = NCLRKeymap.shared.buttonStyle;
    [self.styleControl addTarget:self action:@selector(styleChanged:)
                forControlEvents:UIControlEventValueChanged];
    UIStackView *settings = [[UIStackView alloc] initWithArrangedSubviews:
        @[self.styleControl, self.sizeRow, opacityRow,
          self.modeControl, dynamicRow, virtualRow, leftRow, sprintRow, sensitivityRow, deadzoneRow, sprintButtonRow, iconLabelsRow]];
    settings.axis = UILayoutConstraintAxisVertical;
    settings.spacing = 8.0;
    settings.hidden = YES;
    self.touchSettings = settings;
    UIStackView *menuStack = [[UIStackView alloc] initWithArrangedSubviews:@[self.menuToggle, settings]];
    menuStack.axis = UILayoutConstraintAxisVertical;
    menuStack.spacing = 8.0;
    menuStack.translatesAutoresizingMaskIntoConstraints = NO;
    [menu addSubview:menuStack];
    [NSLayoutConstraint activateConstraints:@[
        [menuStack.leadingAnchor constraintEqualToAnchor:menu.leadingAnchor constant:12.0],
        [menuStack.trailingAnchor constraintEqualToAnchor:menu.trailingAnchor constant:-12.0],
        [menuStack.topAnchor constraintEqualToAnchor:menu.topAnchor constant:10.0],
        [menuStack.bottomAnchor constraintEqualToAnchor:menu.bottomAnchor constant:-10.0],
    ]];
    UIView *previewCard = [self card];
    self.canvasStatus = [self label:@"触控布局" size:15 weight:UIFontWeightSemibold
                              color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.canvasStatus.lineBreakMode = NSLineBreakByTruncatingTail;
    self.undoTool = [self canvasTool:@"arrow.uturn.backward" label:@"撤销" action:@selector(undoTapped)];
    self.redoTool = [self canvasTool:@"arrow.uturn.forward" label:@"重做" action:@selector(redoTapped)];
    UIButton *keyboardTool = [self canvasTool:@"keyboard" label:@"编辑系统键盘按钮位置"
                                       action:@selector(editKeyboardOverlay)];
    self.gridTool = [self canvasTool:@"grid" label:@"显示或隐藏网格" action:@selector(toggleGrid)];
    self.canvasClose = [self canvasTool:@"arrow.up.left.and.arrow.down.right" label:@"全屏编辑" action:@selector(toggleCanvas)];
    UIButton *more = [self canvasTool:@"ellipsis" label:@"更多布局操作" action:NULL];
    __weak typeof(self) weakEditor = self;
    more.menu = [UIMenu menuWithChildren:@[
        [UIAction actionWithTitle:@"添加触控键" image:[UIImage systemImageNamed:@"plus"] identifier:nil
                         handler:^(__kindof UIAction *action) { [weakEditor addKeyTapped]; }],
        [UIAction actionWithTitle:@"导入布局" image:[UIImage systemImageNamed:@"square.and.arrow.down"] identifier:nil
                         handler:^(__kindof UIAction *action) { [weakEditor importKeymap]; }],
        [UIAction actionWithTitle:@"导出布局" image:[UIImage systemImageNamed:@"square.and.arrow.up"] identifier:nil
                         handler:^(__kindof UIAction *action) { [weakEditor exportKeymap]; }],
        [UIAction actionWithTitle:@"重置布局" image:[UIImage systemImageNamed:@"arrow.counterclockwise"] identifier:nil
                         handler:^(__kindof UIAction *action) { [weakEditor resetLayoutTapped]; }],
    ]];
    more.showsMenuAsPrimaryAction = YES;
    UIButton *addKeyTool = [self canvasTool:@"plus" label:@"添加触控键" action:@selector(addKeyTapped)];
    UIStackView *toolbar = [[UIStackView alloc] initWithArrangedSubviews:
        @[self.canvasStatus, self.undoTool, self.redoTool, addKeyTool, keyboardTool,
          self.gridTool, self.canvasClose, more]];
    toolbar.alignment = UIStackViewAlignmentCenter;
    toolbar.spacing = 2;
    toolbar.translatesAutoresizingMaskIntoConstraints = NO;
    [self.canvasStatus setContentCompressionResistancePriority:UILayoutPriorityDefaultLow
                                                       forAxis:UILayoutConstraintAxisHorizontal];
    [self updateCanvasTools];
    NCLRKeyCanvas *keyCanvas = [[NCLRKeyCanvas alloc] init];
    __weak typeof(self) weakLayout = self;
    keyCanvas.layoutKeys = ^{ [weakLayout layoutPreviewKeys]; };
    self.preview = keyCanvas;
    self.preview.translatesAutoresizingMaskIntoConstraints = NO;
    self.preview.backgroundColor = NCLRSunkenSurface();
    self.preview.layer.cornerRadius = 12.0;
    self.preview.clipsToBounds = YES;
    self.layoutScreenControl = [[UISegmentedControl alloc] initWithItems:@[@"游戏内", @"背包", @"暂停"]];
    self.layoutScreenControl.translatesAutoresizingMaskIntoConstraints = NO;
    self.layoutScreenControl.selectedSegmentIndex = 0;
    self.layoutScreenControl.accessibilityLabel = @"选择触控布局界面";
    [self.layoutScreenControl addTarget:self action:@selector(layoutScreenChanged)
                       forControlEvents:UIControlEventValueChanged];
    [previewCard addSubview:toolbar];
    [previewCard addSubview:self.layoutScreenControl];
    [previewCard addSubview:self.preview];
    self.previewCard = previewCard;
    self.previewHeight = [self.preview.heightAnchor constraintEqualToConstant:200.0];
    [NSLayoutConstraint activateConstraints:@[
        [toolbar.leadingAnchor constraintEqualToAnchor:previewCard.leadingAnchor constant:12],
        [toolbar.trailingAnchor constraintEqualToAnchor:previewCard.trailingAnchor constant:-8],
        [toolbar.topAnchor constraintEqualToAnchor:previewCard.topAnchor constant:4],
        [self.preview.centerXAnchor constraintEqualToAnchor:previewCard.centerXAnchor],
        [self.layoutScreenControl.leadingAnchor constraintEqualToAnchor:toolbar.leadingAnchor],
        [self.layoutScreenControl.trailingAnchor constraintEqualToAnchor:toolbar.trailingAnchor],
        [self.layoutScreenControl.topAnchor constraintEqualToAnchor:toolbar.bottomAnchor constant:2],
        [self.preview.topAnchor constraintEqualToAnchor:self.layoutScreenControl.bottomAnchor constant:8],
        [self.preview.widthAnchor constraintLessThanOrEqualToAnchor:previewCard.widthAnchor constant:-24.0],
        [self.preview.bottomAnchor constraintEqualToAnchor:previewCard.bottomAnchor constant:-10.0],
        self.previewHeight,
    ]];
    NSLayoutConstraint *previewAspect = [self.preview.widthAnchor constraintEqualToAnchor:self.preview.heightAnchor multiplier:16.0 / 9.0];
    previewAspect.priority = 999.0;
    previewAspect.active = YES;
    self.grid = [[NCLRGridOverlay alloc] initWithFrame:self.preview.bounds];
    self.grid.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
    self.grid.userInteractionEnabled = NO;
    self.grid.backgroundColor = UIColor.clearColor;
    [self.preview addSubview:self.grid];
    [self updateCanvasTools];

    self.selection = [[UIView alloc] initWithFrame:CGRectZero];
    self.selection.userInteractionEnabled = NO;
    self.selection.backgroundColor = [NCLRAccent() colorWithAlphaComponent:0.16];
    self.selection.layer.cornerRadius = 10.0;
    self.selection.hidden = YES;
    [self.preview addSubview:self.selection];

    self.resizeHandle = [[UIView alloc] initWithFrame:CGRectMake(0, 0, 24, 24)];
    self.resizeHandle.backgroundColor = NCLRAccent();
    self.resizeHandle.layer.cornerRadius = 12.0;
    self.resizeHandle.hidden = YES;
    self.resizeHandle.userInteractionEnabled = YES;
    [self.resizeHandle addGestureRecognizer:[[UIPanGestureRecognizer alloc] initWithTarget:self
                                                                                   action:@selector(resizeKey:)]];
    [self.preview addSubview:self.resizeHandle];

    [self refreshPreviewButtons];
    UIView *keyCard = [self card];
    self.keyEditTitle = [self label:@"选择画布上的按键"
                               size:13.0 weight:UIFontWeightSemibold
                              color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    UILabel *keySizeLabel = [self label:@"高度" size:12.0 weight:UIFontWeightSemibold
                                  color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    UILabel *keyWidthLabel = [self label:@"宽度" size:12.0 weight:UIFontWeightSemibold
                                   color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.keyWidthSlider = [[UISlider alloc] init];
    self.keyWidthSlider.minimumValue = 0.045f;
    self.keyWidthSlider.maximumValue = 1.0f;
    self.keyWidthSlider.value = 0.12f;
    [self.keyWidthSlider addTarget:self action:@selector(keySizeEditingStarted)
                  forControlEvents:UIControlEventTouchDown];
    [self.keyWidthSlider addTarget:self action:@selector(keySizeEditingFinished)
                  forControlEvents:UIControlEventTouchUpInside | UIControlEventTouchUpOutside | UIControlEventTouchCancel];
    self.keyWidthSlider.minimumTrackTintColor = NCLRColor(0.95, 0.95, 0.95, 1.0);
    [self.keyWidthSlider addTarget:self action:@selector(keyWidthChanged:)
                  forControlEvents:UIControlEventValueChanged];
    self.keyWidthValue = [self label:@"0.12" size:11.0 weight:UIFontWeightSemibold
                             color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    self.keyWidthSlider.enabled = NO;
    self.keyWidthValue.textAlignment = NSTextAlignmentRight;
    [self.keyWidthValue.widthAnchor constraintEqualToConstant:48.0].active = YES;
    UIStackView *keyWidthRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[keyWidthLabel, self.keyWidthSlider, self.keyWidthValue]];
    keyWidthRow.axis = UILayoutConstraintAxisHorizontal;
    keyWidthRow.spacing = 10.0;
    keyWidthRow.alignment = UIStackViewAlignmentCenter;
    self.keySizeSlider = [[UISlider alloc] init];
    self.keySizeSlider.minimumValue = 0.045f;
    self.keySizeSlider.maximumValue = 0.45f;
    self.keySizeSlider.value = 0.12f;
    [self.keySizeSlider addTarget:self action:@selector(keySizeEditingStarted)
                  forControlEvents:UIControlEventTouchDown];
    [self.keySizeSlider addTarget:self action:@selector(keySizeEditingFinished)
                  forControlEvents:UIControlEventTouchUpInside | UIControlEventTouchUpOutside | UIControlEventTouchCancel];
    self.keySizeSlider.minimumTrackTintColor = NCLRColor(0.95, 0.95, 0.95, 1.0);
    [self.keySizeSlider addTarget:self action:@selector(keySizeChanged:)
                  forControlEvents:UIControlEventValueChanged];
    self.keySizeValue = [self label:@"0.12" size:11.0 weight:UIFontWeightSemibold
                             color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    self.keySizeSlider.enabled = NO;
    self.keySizeValue.textAlignment = NSTextAlignmentRight;
    [self.keySizeValue.widthAnchor constraintEqualToConstant:48.0].active = YES;
    UIStackView *keySizeRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[keySizeLabel, self.keySizeSlider, self.keySizeValue]];
    keySizeRow.axis = UILayoutConstraintAxisHorizontal;
    keySizeRow.spacing = 10.0;
    keySizeRow.alignment = UIStackViewAlignmentCenter;
    UILabel *keyVisibleLabel = [self label:@"显示" size:12.0 weight:UIFontWeightSemibold
                                    color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.keyVisibleSwitch = [[UISwitch alloc] init];
    self.keyVisibleSwitch.enabled = NO;
    self.keyVisibleSwitch.accessibilityLabel = @"在游戏中显示此按键";
    [self.keyVisibleSwitch addTarget:self action:@selector(keyVisibleChanged:)
                     forControlEvents:UIControlEventValueChanged];
    UIStackView *keyVisibleRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[keyVisibleLabel, self.keyVisibleSwitch]];
    keyVisibleRow.axis = UILayoutConstraintAxisHorizontal;
    keyVisibleRow.alignment = UIStackViewAlignmentCenter;
    keyVisibleRow.spacing = 6;
    self.triggerControl = [[UISegmentedControl alloc] initWithItems:@[@"点按", @"切换"]];
    self.triggerControl.accessibilityLabel = @"按键触发方式";
    self.triggerControl.enabled = NO;
    self.triggerControl.selectedSegmentIndex = 0;
    [self.triggerControl addTarget:self action:@selector(triggerChanged:) forControlEvents:UIControlEventValueChanged];
    UILabel *swipeThroughLabel = [self label:@"穿透滑屏" size:12.0 weight:UIFontWeightSemibold
                                         color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.swipeThroughSwitch = [[UISwitch alloc] init];
    self.swipeThroughSwitch.enabled = NO;
    self.swipeThroughSwitch.onTintColor = NCLRAccent();
    self.swipeThroughSwitch.accessibilityLabel = @"允许拖动穿过此按键转动视角";
    [self.swipeThroughSwitch addTarget:self action:@selector(swipeThroughChanged:)
                      forControlEvents:UIControlEventValueChanged];
    UIStackView *swipeThroughRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[swipeThroughLabel, [UIView new], self.swipeThroughSwitch]];
    swipeThroughRow.axis = UILayoutConstraintAxisHorizontal;
    swipeThroughRow.alignment = UIStackViewAlignmentCenter;
    swipeThroughRow.spacing = 8;
    UILabel *inspectorTitle = [self eyebrow:@"选中按键"];
    inspectorTitle.textColor = NCLRAccent();
    self.keyEditTitle.numberOfLines = 1;
    [self.keyEditTitle setContentCompressionResistancePriority:UILayoutPriorityDefaultLow
                                                      forAxis:UILayoutConstraintAxisHorizontal];
    self.deleteKeyButton = [self button:@"删除按键" action:@selector(deleteSelectedKey) primary:NO];
    self.deleteKeyButton.enabled = NO;
    [self.deleteKeyButton setTitleColor:NCLRDarkMode ? [UIColor colorWithRed:1 green:0.57 blue:0.57 alpha:1]
                                                   : [UIColor colorWithRed:0.62 green:0.12 blue:0.17 alpha:1]
                               forState:UIControlStateNormal];
    self.keyCoordinates = [self label:@"X —   Y —" size:12 weight:UIFontWeightMedium color:NCLRAccent()];
    self.keyCoordinates.font = [UIFont monospacedDigitSystemFontOfSize:12 weight:UIFontWeightMedium];
    NSMutableArray<UIView *> *inspector = [@[inspectorTitle, self.keyEditTitle, self.keyCoordinates] mutableCopy];
    for (NSString *axis in @[@"X", @"Y"]) {
        UISlider *slider = [[UISlider alloc] init];
        slider.minimumValue = 0.025;
        slider.maximumValue = 0.975;
        slider.enabled = NO;
        slider.accessibilityLabel = [axis stringByAppendingString:@" 坐标"];
        slider.minimumTrackTintColor = NCLRAccent();
        [slider addTarget:self action:@selector(keySizeEditingStarted) forControlEvents:UIControlEventTouchDown];
        [slider addTarget:self action:@selector(keySizeEditingFinished)
         forControlEvents:UIControlEventTouchUpInside | UIControlEventTouchUpOutside | UIControlEventTouchCancel];
        [slider addTarget:self action:@selector(keyCoordinateChanged:) forControlEvents:UIControlEventValueChanged];
        if ([axis isEqualToString:@"X"]) self.keyXSlider = slider; else self.keyYSlider = slider;
        UILabel *axisLabel = [self label:axis size:12 weight:UIFontWeightSemibold color:NCLRAccent()];
        UIStackView *row = [[UIStackView alloc] initWithArrangedSubviews:@[axisLabel, slider]];
        row.alignment = UIStackViewAlignmentCenter;
        row.spacing = 10;
        [inspector addObject:row];
    }
    [inspector addObjectsFromArray:@[keyWidthRow, keySizeRow, keyVisibleRow,
                                      self.triggerControl, swipeThroughRow, self.deleteKeyButton]];
    UIStackView *keyStack = [[UIStackView alloc] initWithArrangedSubviews:inspector];
    keyStack.axis = UILayoutConstraintAxisVertical;
    keyStack.spacing = 9.0;
    keyStack.translatesAutoresizingMaskIntoConstraints = NO;
    [keyCard addSubview:keyStack];
    [NSLayoutConstraint activateConstraints:@[
        [keyStack.leadingAnchor constraintEqualToAnchor:keyCard.leadingAnchor constant:16.0],
        [keyStack.trailingAnchor constraintEqualToAnchor:keyCard.trailingAnchor constant:-16.0],
        [keyStack.topAnchor constraintEqualToAnchor:keyCard.topAnchor constant:14.0],
        [keyStack.bottomAnchor constraintEqualToAnchor:keyCard.bottomAnchor constant:-14.0],
    ]];
    self.editorInspector = keyCard;
    self.inspectorWidth = [keyCard.widthAnchor constraintEqualToConstant:222];
    self.editorWorkspace = [[UIStackView alloc] initWithArrangedSubviews:@[previewCard, keyCard]];
    self.editorWorkspace.axis = UILayoutConstraintAxisVertical;
    self.editorWorkspace.spacing = 12;
    [self.stack addArrangedSubview:self.editorWorkspace];
    UIButton *keyboardLayout = [self button:@"编辑系统键盘按钮位置"
                                     action:@selector(editKeyboardOverlay) primary:NO];
    [self.stack addArrangedSubview:keyboardLayout];
    [self.stack addArrangedSubview:menu];

    UIButton *save = [self button:@"保存" action:@selector(saveKeymap) primary:YES];
    UIButton *exit = [self button:@"退出" action:@selector(exitKeymap) primary:NO];
    UIStackView *actions = [[UIStackView alloc] initWithArrangedSubviews:@[save, exit]];
    actions.axis = UILayoutConstraintAxisHorizontal;
    actions.spacing = 10.0;
    actions.distribution = UIStackViewDistributionFillEqually;
    [self.stack addArrangedSubview:actions];
}

- (void)refreshPreviewButtons {
    NSMutableArray<NSString *> *canvasKeys = [NCLRKeymap.shared.bindings.allKeys mutableCopy];
    for (NSDictionary *item in NCLRKeymap.shared.menuKeys) {
        NSString *identifier = item[@"id"];
        if (identifier.length > 0) [canvasKeys addObject:identifier];
    }
    for (NSString *key in canvasKeys) {
        if (self.previewButtons[key] || [key isEqualToString:@"forward"] || [key isEqualToString:@"back"] ||
            [key isEqualToString:@"left"] || [key isEqualToString:@"right"]) {
            continue;
        }
        UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
        button.accessibilityIdentifier = key;
        BOOL move = [key isEqualToString:@"move"];
        if (move) {
            [button setTitle:nil forState:UIControlStateNormal];
            button.backgroundColor = NCLRSurface();
            UIView *knob = [[UIView alloc] initWithFrame:CGRectZero];
            knob.tag = 991;
            knob.userInteractionEnabled = NO;
            knob.backgroundColor = NCLRAccent();
            knob.layer.cornerRadius = 8.0;
            [button addSubview:knob];
            UILabel *caption = [self label:@"移动" size:9.0 weight:UIFontWeightSemibold
                                         color:NCLRColor(0.92, 0.92, 0.92, 1.0)];
            caption.tag = 992;
            caption.textAlignment = NSTextAlignmentCenter;
            caption.userInteractionEnabled = NO;
            caption.translatesAutoresizingMaskIntoConstraints = YES;
            [button addSubview:caption];
        } else {
            NSString *binding = [NCLRKeymap.shared labelForCanvasKey:key];
            button.accessibilityLabel = binding;
            NSString *caption = [binding isEqualToString:@"MouseLeft"] ? @"左键"
                : [binding isEqualToString:@"MouseRight"] ? @"右键"
                : [binding isEqualToString:@"MouseMiddle"] ? @"中键"
                : [binding isEqualToString:@"Space"] ? @"空格" : binding;
            [button setTitle:caption forState:UIControlStateNormal];
            [button setTitleColor:NCLRColor(0.04, 0.04, 0.04, 1.0) forState:UIControlStateNormal];
            button.titleLabel.font = [UIFont monospacedSystemFontOfSize:11.0 weight:UIFontWeightBold];
            button.backgroundColor = NCLRColor(0.95, 0.95, 0.95, 0.86);
            button.layer.cornerRadius = 8.0;
        }
        [button addGestureRecognizer:[[UIPanGestureRecognizer alloc] initWithTarget:self
                                                                            action:@selector(dragKey:)]];
        [button addGestureRecognizer:[[UITapGestureRecognizer alloc] initWithTarget:self
                                                                              action:@selector(tapKey:)]];
        [self.preview addSubview:button];
        self.previewButtons[key] = button;
    }
    [self.preview bringSubviewToFront:self.selection];
    [self.preview bringSubviewToFront:self.resizeHandle];
    [self.preview setNeedsLayout];
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    BOOL wide = !self.canvasFullscreen && CGRectGetWidth(self.view.bounds) >= 720;
    UILayoutConstraintAxis axis = wide ? UILayoutConstraintAxisHorizontal : UILayoutConstraintAxisVertical;
    if (self.editorWorkspace.axis != axis) {
        self.inspectorWidth.active = NO;
        self.editorWorkspace.axis = axis;
        self.inspectorWidth.active = wide;
    }
}

- (UIButton *)canvasTool:(NSString *)symbol label:(NSString *)label action:(SEL)action {
    UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
    button.translatesAutoresizingMaskIntoConstraints = NO;
    button.tintColor = NCLRColor(0.94, 0.94, 0.94, 1.0);
    button.accessibilityLabel = label;
    [button setImage:[UIImage systemImageNamed:symbol] forState:UIControlStateNormal];
    [NSLayoutConstraint activateConstraints:@[
        [button.widthAnchor constraintEqualToConstant:44],
        [button.heightAnchor constraintEqualToConstant:44],
    ]];
    if (action) [button addTarget:self action:action forControlEvents:UIControlEventTouchUpInside];
    return button;
}

- (void)updateCanvasTools {
    self.undoTool.enabled = self.undoStack.count > 0;
    self.redoTool.enabled = self.redoStack.count > 0;
    self.gridTool.tintColor = self.grid.hidden ? NCLRColor(0.94, 0.94, 0.94, 1.0) : NCLRAccent();
    self.gridTool.accessibilityValue = self.grid.hidden ? @"已隐藏" : @"已显示";
}

- (void)toggleMenu {
    self.touchSettings.hidden = !self.touchSettings.hidden;
    [self.menuToggle setTitle:(self.touchSettings.hidden ? @"触控设置  ▾" : @"触控设置  ▴")
                     forState:UIControlStateNormal];
}

- (void)sizePresetChanged:(UISegmentedControl *)control {
    CGFloat sizes[3] = {0.85, 1.0, 1.15};
    self.sizeSlider.value = sizes[control.selectedSegmentIndex];
    [self sizeChanged:self.sizeSlider];
}

- (void)sizeChanged:(UISlider *)slider {
    self.sizeValue.text = [NSString stringWithFormat:@"%.2fx", slider.value];
    NCLRKeymap.shared.buttonSize = slider.value;
    for (UIButton *button in self.keyButtons) {
        button.titleLabel.font = [UIFont monospacedSystemFontOfSize:14.0 * slider.value
                                                              weight:UIFontWeightSemibold];
    }
    [self.preview setNeedsLayout];
}

- (BOOL)showsKeyOnCanvas:(NSString *)key {
    NSInteger screen = self.layoutScreenControl.selectedSegmentIndex;
    if (screen == 1 || screen == 2) {
        NSString *screenName = screen == 1 ? @"inventory" : @"pause";
        for (NSDictionary *item in NCLRKeymap.shared.menuKeys) {
            if ([item[@"id"] isEqual:key] && [item[@"screen"] isEqual:screenName]) return YES;
        }
        if (screen == 1) {
            return [key isEqualToString:NCLRInventoryEscape] ||
                   [key isEqualToString:NCLRInventoryKeyboard];
        }
        return [key isEqualToString:NCLRPauseEscape] ||
               [key isEqualToString:NCLRPauseKeyboard];
    }
    return !NCLRIsMenuKey(key) && ![NCLRKeymap.shared isMenuCanvasKey:key];
}

- (void)layoutScreenChanged {
    NSInteger screen = self.layoutScreenControl.selectedSegmentIndex;
    NSString *key = screen == 1 ? NCLRInventoryEscape : screen == 2 ? NCLRPauseEscape : nil;
    [self selectKey:key];
}

- (void)updateCoordinateReadout {
    NSDictionary *position = self.selectedKey ? NCLRKeymap.shared.positions[self.selectedKey] : nil;
    self.keyXSlider.enabled = position != nil;
    self.keyYSlider.enabled = position != nil;
    if (!position) {
        self.keyCoordinates.text = @"X —   Y —";
        return;
    }
    self.keyXSlider.value = [position[@"x"] doubleValue];
    self.keyYSlider.value = [position[@"y"] doubleValue];
    self.keyCoordinates.text = [NSString stringWithFormat:@"X %.1f%%   Y %.1f%%",
        100 * [position[@"x"] doubleValue], 100 * [position[@"y"] doubleValue]];
}

- (void)keyCoordinateChanged:(UISlider *)sender {
    if (!self.selectedKey.length) return;
    NSMutableDictionary *position = [NCLRKeymap.shared.positions[self.selectedKey] mutableCopy];
    if (!position) return;
    NSDictionary *before = sender.isTracking ? nil : [self keyLayoutSnapshot];
    position[sender == self.keyXSlider ? @"x" : @"y"] = @(sender.value);
    NCLRKeymap.shared.positions[self.selectedKey] = position;
    if (before) {
        [self pushUndo:before];
        [NCLRKeymap.shared save];
    }
    [self updateCoordinateReadout];
    [self.preview setNeedsLayout];
}

- (void)layoutPreviewKeys {
    if (self.preview.bounds.size.width <= 0.0 || self.preview.bounds.size.height <= 0.0) {
        return;
    }
    self.grid.frame = self.preview.bounds;
    for (NSString *key in self.previewButtons) {
        UIButton *button = self.previewButtons[key];
        // A menu key added here lives in `menuKeys`, not `bindings`; requiring a
        // binding hid it from the editor while the game still drew it on the
        // pause/inventory screen.
        BOOL exists = NCLRKeymap.shared.bindings[key] != nil ||
            [NCLRKeymap.shared isMenuCanvasKey:key];
        button.hidden = ![self showsKeyOnCanvas:key] ||
            [NCLRKeymap.shared.deletedKeys containsObject:key] || !exists;
        if (button.hidden) continue;
        NSDictionary *position = key.length ? NCLRKeymap.shared.positions[key] : nil;
        if (position == nil) position = @{ @"x" : @0.5, @"y" : @0.5, @"size" : @0.08, @"width" : @0.08 };
        CGFloat x = [position[@"x"] doubleValue];
        CGFloat y = [position[@"y"] doubleValue];
        CGRect area = [self previewContentRect];
        BOOL menuKey = NCLRIsMenuKey(key);
        CGFloat scale = menuKey ? 1.0 : NCLRKeymap.shared.buttonSize;
        CGFloat size = [position[@"size"] doubleValue] * area.size.height * scale;
        CGFloat width = NCLRKeyWidthForPosition(position, key) * area.size.height * scale;
        size = MIN(area.size.height, MAX(menuKey ? 1.0 : 26.0, size));
        width = MIN(area.size.width, MAX(menuKey ? 1.0 : 26.0, width));
        CGFloat centerX = area.origin.x + x * area.size.width;
        CGFloat centerY = area.origin.y + y * area.size.height;
        centerX = MAX(CGRectGetMinX(area) + width / 2.0,
                      MIN(CGRectGetMaxX(area) - width / 2.0, centerX));
        centerY = MAX(CGRectGetMinY(area) + size / 2.0,
                      MIN(CGRectGetMaxY(area) - size / 2.0, centerY));
        button.frame = CGRectMake(centerX - width / 2.0, centerY - size / 2.0, width, size);
        button.titleLabel.font = [UIFont monospacedSystemFontOfSize:MAX(9.0, 11.0 * NCLRKeymap.shared.buttonSize)
                                                              weight:UIFontWeightBold];
        BOOL move = [key isEqualToString:@"move"];
        BOOL hidden = [NCLRKeymap.shared isHidden:key];
        BOOL selected = [key isEqualToString:self.selectedKey];
        button.alpha = 1.0;
        UIColor *keyInk = hidden || move ? NCLRColor(0.95, 0.95, 0.95, 1.0)
            : NCLRDarkMode ? UIColor.blackColor : UIColor.whiteColor;
        button.backgroundColor = hidden || move ? NCLRSurface() : NCLRAccent();
        [button setTitleColor:keyInk forState:UIControlStateNormal];
        button.titleLabel.adjustsFontSizeToFitWidth = YES;
        button.titleLabel.minimumScaleFactor = 0.65;
        button.accessibilityValue = hidden ? @"游戏中隐藏" : @"游戏中显示";
        button.layer.cornerRadius = move ? size / 2.0 : 8.0;
        UIView *knob = [button viewWithTag:991];
        UILabel *caption = (UILabel *)[button viewWithTag:992];
        if (move) {
            CGFloat knobSize = MAX(18.0, size * 0.42);
            knob.frame = CGRectMake((size - knobSize) / 2.0, (size - knobSize) / 2.0 - 4.0, knobSize, knobSize);
            knob.layer.cornerRadius = knobSize / 2.0;
            caption.frame = CGRectMake(0.0, size - 18.0, size, 14.0);
        }
    }
    [self updateSelection];
}

- (void)selectKey:(NSString *)key {
    BOOL menuCanvasKey = [NCLRKeymap.shared isMenuCanvasKey:key];
    if (key && ([NCLRKeymap.shared.deletedKeys containsObject:key] ||
                (!NCLRKeymap.shared.bindings[key] && !menuCanvasKey))) key = nil;
    self.selectedKey = key;
    self.deleteKeyButton.enabled = key.length > 0 && (!NCLRIsMenuKey(key));
    self.triggerControl.enabled = key.length > 0 && !NCLRIsMenuKey(key) && !menuCanvasKey && ![key isEqualToString:@"move"];
    self.triggerControl.selectedSegmentIndex = key.length > 0 &&
        [NCLRKeymap.shared.triggerModes[key] isEqualToString:@"toggle"] ? 1 : 0;
    self.swipeThroughSwitch.enabled = key.length > 0 && !NCLRIsMenuKey(key) &&
        !menuCanvasKey && ![key isEqualToString:@"move"] &&
        ![key isEqualToString:@"keyboard"];
    self.swipeThroughSwitch.on = key.length > 0 &&
        [NCLRKeymap.shared.swipeThroughKeys containsObject:key];
    self.keySizeSlider.enabled = key.length > 0;
    self.keyVisibleSwitch.enabled = key.length > 0 && !NCLRIsMenuKey(key) && !menuCanvasKey;
    NSDictionary *position = key.length ? NCLRKeymap.shared.positions[key] : nil;
    CGFloat size = [position[@"size"] doubleValue];
    if (size <= 0.0) size = 0.12;
    CGFloat width = position ? NCLRKeyWidthForPosition(position, key) : 0.12;
    self.keySizeSlider.value = size;
    self.keySizeValue.text = [NSString stringWithFormat:@"%.2f", size];
    self.keyWidthSlider.value = width;
    self.keyWidthValue.text = [NSString stringWithFormat:@"%.2f", width];
    self.keyWidthSlider.enabled = key.length > 0;
    self.keyVisibleSwitch.on = key.length > 0 && ![NCLRKeymap.shared isHidden:key];
    NSString *caption = key.length ? [self.previewButtons[key] titleForState:UIControlStateNormal] : nil;
    self.keyEditTitle.text = key.length > 0 ? (caption ?: @"移动摇杆") : @"选择画布上的按键";
    self.canvasStatus.text = caption ?: @"触控布局";
    [self updateCoordinateReadout];
    [self updateCanvasTools];
    [self.preview setNeedsLayout];
}

- (NSDictionary *)keyLayoutSnapshot {
    NCLRKeymap *keymap = NCLRKeymap.shared;
    return @{@"positions": [keymap.positions copy], @"hidden": [keymap.hiddenKeys copy],
             @"bindings": [keymap.bindings copy], @"deletedKeys": [keymap.deletedKeys copy],
             @"menuKeys": [keymap.menuKeys mutableCopy],
             @"triggerModes": [keymap.triggerModes copy] ?: @{},
             @"swipeThrough": [keymap.swipeThroughKeys copy] ?: [NSSet set]};
}

- (void)deleteSelectedKey {
    NSString *key = self.selectedKey;
    if (!key.length || NCLRIsMenuKey(key)) return;
    NSDictionary *before = [self keyLayoutSnapshot];
    if ([NCLRKeymap.shared isMenuCanvasKey:key]) {
        NSMutableArray *kept = [NSMutableArray array];
        for (NSDictionary *item in NCLRKeymap.shared.menuKeys) {
            if (![item[@"id"] isEqual:key]) [kept addObject:item];
        }
        NCLRKeymap.shared.menuKeys = kept;
        [NCLRKeymap.shared.positions removeObjectForKey:key];
    } else {
        [NCLRKeymap.shared.deletedKeys addObject:key];
    }
    [NCLRKeymap.shared.swipeThroughKeys removeObject:key];
    [self pushUndo:before];
    [NCLRKeymap.shared save];
    [self selectKey:nil];
}

- (void)restoreKeyLayoutSnapshot:(NSDictionary *)snapshot {
    NCLRKeymap *keys = NCLRKeymap.shared;
    keys.positions = [snapshot[@"positions"] mutableCopy];
    keys.hiddenKeys = [snapshot[@"hidden"] mutableCopy];
    keys.bindings = [snapshot[@"bindings"] mutableCopy];
    keys.deletedKeys = [snapshot[@"deletedKeys"] mutableCopy];
    keys.menuKeys = [snapshot[@"menuKeys"] mutableCopy] ?: [NSMutableArray array];
    keys.triggerModes = [snapshot[@"triggerModes"] mutableCopy];
    keys.swipeThroughKeys = [snapshot[@"swipeThrough"] mutableCopy] ?: [NSMutableSet set];
    [keys save];
    [self refreshPreviewButtons];
    [self selectKey:self.selectedKey];
}

- (void)triggerChanged:(UISegmentedControl *)sender {
    if (!sender.enabled || self.selectedKey.length == 0) return;
    NCLRKeymap *keymap = NCLRKeymap.shared;
    NSDictionary *before = [self keyLayoutSnapshot];
    if (!keymap.triggerModes) keymap.triggerModes = [NSMutableDictionary dictionary];
    keymap.triggerModes[self.selectedKey] = sender.selectedSegmentIndex == 1 ? @"toggle" : @"tap";
    [self pushUndo:before];
    [keymap save];
}

- (void)swipeThroughChanged:(UISwitch *)sender {
    if (!sender.enabled || self.selectedKey.length == 0) return;
    NCLRKeymap *keymap = NCLRKeymap.shared;
    NSDictionary *before = [self keyLayoutSnapshot];
    if (!keymap.swipeThroughKeys) keymap.swipeThroughKeys = [NSMutableSet set];
    if (sender.on) [keymap.swipeThroughKeys addObject:self.selectedKey];
    else [keymap.swipeThroughKeys removeObject:self.selectedKey];
    [self pushUndo:before];
    [keymap save];
}

- (void)keySizeEditingStarted {
    self.gestureStartPositions = [self keyLayoutSnapshot];
}

- (void)keySizeEditingFinished {
    [self pushUndo:self.gestureStartPositions];
    self.gestureStartPositions = nil;
    [NCLRKeymap.shared save];
}

- (void)keySizeChanged:(UISlider *)sender {
    if (self.selectedKey.length == 0) return;
    NSDictionary *old = NCLRKeymap.shared.positions[self.selectedKey];
    NCLRKeymap.shared.positions[self.selectedKey] = @{
        @"x" : old[@"x"] ?: @0.5,
        @"y" : old[@"y"] ?: @0.5,
        @"size" : @(sender.value),
        @"width" : @(NCLRKeyWidthForPosition(old, self.selectedKey)),
    };
    self.keySizeValue.text = [NSString stringWithFormat:@"%.2f", sender.value];
    if (!sender.isTracking) [NCLRKeymap.shared save];
    [self.preview setNeedsLayout];
}

- (void)keyWidthChanged:(UISlider *)sender {
    if (self.selectedKey.length == 0) return;
    NSDictionary *old = NCLRKeymap.shared.positions[self.selectedKey];
    NCLRKeymap.shared.positions[self.selectedKey] = @{
        @"x" : old[@"x"] ?: @0.5,
        @"y" : old[@"y"] ?: @0.5,
        @"size" : old[@"size"] ?: @0.12,
        @"width" : @(sender.value),
    };
    self.keyWidthValue.text = [NSString stringWithFormat:@"%.2f", sender.value];
    if (!sender.isTracking) [NCLRKeymap.shared save];
    [self.preview setNeedsLayout];
}

- (void)keyVisibleChanged:(UISwitch *)sender {
    if (self.selectedKey.length == 0) return;
    NSDictionary *before = [self keyLayoutSnapshot];
    [NCLRKeymap.shared setHidden:!sender.on forKey:self.selectedKey];
    [self pushUndo:before];
    [NCLRKeymap.shared save];
    [self.preview setNeedsLayout];
}

- (void)updateSelection {
    if (self.selectedKey.length == 0) {
        self.selection.hidden = YES;
        self.resizeHandle.hidden = YES;
        return;
    }
    UIButton *button = self.previewButtons[self.selectedKey];
    if (button == nil) {
        self.selection.hidden = YES;
        self.resizeHandle.hidden = YES;
        return;
    }
    CGRect frame = CGRectInset(button.frame, -3.0, -3.0);
    self.selection.frame = frame;
    self.selection.hidden = NO;
    self.resizeHandle.center = CGPointMake(CGRectGetMaxX(frame), CGRectGetMaxY(frame));
    self.resizeHandle.hidden = NO;
}

- (void)tapKey:(UITapGestureRecognizer *)sender {
    UIButton *button = (UIButton *)sender.view;
    [self selectKey:button.accessibilityIdentifier];
}

- (void)dragKey:(UIPanGestureRecognizer *)sender {
    UIButton *button = (UIButton *)sender.view;
    NSString *key = button.accessibilityIdentifier;
    if (key.length == 0) {
        return;
    }
    CGRect area = [self previewContentRect];
    if (CGRectIsEmpty(area)) return;
    if (sender.state == UIGestureRecognizerStateBegan) {
        [self selectKey:key];
        NSDictionary *savedPosition = NCLRKeymap.shared.positions[key];
        CGFloat x = [savedPosition[@"x"] doubleValue];
        CGFloat y = [savedPosition[@"y"] doubleValue];
        self.dragStartCenter = savedPosition
            ? CGPointMake(area.origin.x + x * area.size.width, area.origin.y + y * area.size.height)
            : button.center;
        self.gestureStartPositions = [self keyLayoutSnapshot];
        [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleLight] impactOccurred];
    }
    CGPoint translation = [sender translationInView:self.preview];
    CGFloat cx = self.dragStartCenter.x + translation.x;
    CGFloat cy = self.dragStartCenter.y + translation.y;
    CGFloat x = MAX(0.025, MIN(0.975, (cx - area.origin.x) / area.size.width));
    CGFloat y = MAX(0.025, MIN(0.975, (cy - area.origin.y) / area.size.height));
    // Light magnetic snapping: edges and the centres of other keys. It only
    // engages within 1.8% so free placement near a guide still works.
    if (x < 0.043) x = 0.025;
    if (x > 0.957) x = 0.975;
    if (y < 0.043) y = 0.025;
    if (y > 0.957) y = 0.975;
    for (NSString *other in NCLRKeymap.shared.positions) {
        if (![self showsKeyOnCanvas:other] || [other isEqualToString:key] || [NCLRKeymap.shared.deletedKeys containsObject:other]) continue;
        NSDictionary *p = NCLRKeymap.shared.positions[other];
        CGFloat ox = [p[@"x"] doubleValue], oy = [p[@"y"] doubleValue];
        if (fabs(x - ox) < 0.018) x = ox;
        if (fabs(y - oy) < 0.018) y = oy;
    }
    NSDictionary *old = NCLRKeymap.shared.positions[key];
    NCLRKeymap.shared.positions[key] = @{
        @"x" : @(x),
        @"y" : @(y),
        @"size" : old[@"size"] ?: @0.12,
        @"width" : @(NCLRKeyWidthForPosition(old, key)),
    };
    [self updateCoordinateReadout];
    [self.preview setNeedsLayout];
    [self.preview layoutIfNeeded];
    if (sender.state == UIGestureRecognizerStateEnded ||
        sender.state == UIGestureRecognizerStateCancelled) {
        [self pushUndo:self.gestureStartPositions];
        self.gestureStartPositions = nil;
        [NCLRKeymap.shared save];
        [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleMedium] impactOccurred];
        [self.preview setNeedsLayout];
    }
}

- (void)resizeKey:(UIPanGestureRecognizer *)sender {
    if (sender.state == UIGestureRecognizerStateBegan) {
        self.gestureStartPositions = [self keyLayoutSnapshot];
    }
    if (self.selectedKey.length == 0) {
        return;
    }
    UIButton *button = self.previewButtons[self.selectedKey];
    if (button == nil) {
        return;
    }
    CGPoint point = [sender locationInView:self.preview];
    CGFloat distance = NCLRIsMenuKey(self.selectedKey) ? fabs(point.y - button.center.y)
        : hypot(point.x - button.center.x, point.y - button.center.y);
    CGFloat size = MAX(NCLRIsMenuKey(self.selectedKey) ? 1.0 : 28.0, distance * 2.0);
    CGRect area = [self previewContentRect];
    CGFloat normalized = size / MAX(1.0, area.size.height * (NCLRIsMenuKey(self.selectedKey) ? 1.0 : NCLRKeymap.shared.buttonSize));
    normalized = MAX(0.045, MIN(0.45, normalized));
    NSDictionary *old = NCLRKeymap.shared.positions[self.selectedKey];
    CGFloat oldWidth = NCLRKeyWidthForPosition(old, self.selectedKey);
    CGFloat oldSize = [old[@"size"] doubleValue];
    CGFloat width = normalized * (oldSize > 0.0 ? oldWidth / oldSize : 1.0);
    width = MAX(0.045, MIN(1.0, width));
    NCLRKeymap.shared.positions[self.selectedKey] = @{
        @"x" : old[@"x"] ?: @0.5,
        @"y" : old[@"y"] ?: @0.5,
        @"size" : @(normalized),
        @"width" : @(width),
    };
    if (sender.state == UIGestureRecognizerStateEnded ||
        sender.state == UIGestureRecognizerStateCancelled) {
        [self pushUndo:self.gestureStartPositions];
        self.gestureStartPositions = nil;
        [NCLRKeymap.shared save];
        [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleMedium] impactOccurred];
    }
    [self.preview setNeedsLayout];
}

- (void)pushUndo:(NSDictionary *)snapshot {
    if (snapshot == nil || [snapshot isEqualToDictionary:[self keyLayoutSnapshot]]) return;
    [self.undoStack addObject:snapshot];
    if (self.undoStack.count > 30) [self.undoStack removeObjectAtIndex:0];
    [self.redoStack removeAllObjects];
    [self updateCanvasTools];
}

- (void)undoTapped {
    if (self.undoStack.count == 0) return;
    NSDictionary *previous = self.undoStack.lastObject;
    [self.undoStack removeLastObject];
    [self.redoStack addObject:[self keyLayoutSnapshot]];
    [self restoreKeyLayoutSnapshot:previous];
    [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleLight] impactOccurred];
}

- (void)redoTapped {
    if (self.redoStack.count == 0) return;
    NSDictionary *next = self.redoStack.lastObject;
    [self.redoStack removeLastObject];
    [self.undoStack addObject:[self keyLayoutSnapshot]];
    [self restoreKeyLayoutSnapshot:next];
    [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleLight] impactOccurred];
}

- (void)toggleGrid {
    self.grid.hidden = !self.grid.hidden;
    [self updateCanvasTools];
}

- (void)resetLayoutTapped {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"重置布局"
                                                                   message:@"当前预设的位置和显隐会被恢复为默认值。"
                                                            preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    [alert addAction:[UIAlertAction actionWithTitle:@"重置" style:UIAlertActionStyleDestructive
                                            handler:^(UIAlertAction *action) {
        NSDictionary *before = [self keyLayoutSnapshot];
        [NCLRKeymap.shared resetLayout];
        [self pushUndo:before];
        [NCLRKeymap.shared save];
        [self selectKey:self.selectedKey];
        [self.preview setNeedsLayout];
    }]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (NSArray<NSString *> *)controlKeys {
    return @[@"move", @"jump", @"sneak", @"sprint", @"attack",
             @"use", @"inventory", @"chat", @"pause", @"settings",
             @"debug", @"perspective", @"offhand", @"shield", @"keyboard"];
}

- (void)deadzoneChanged:(UISlider *)slider {
    NCLRKeymap.shared.joystickDeadzone = slider.value;
    self.deadzoneValue.text = [NSString stringWithFormat:@"%.0f%%", slider.value * 100.0];
}

- (void)sprintButtonChanged:(UISwitch *)sender {
    NCLRKeymap.shared.sprintButton = sender.on;
}

- (void)leftHandedChanged:(UISwitch *)sender {
    NCLRKeymap.shared.leftHanded = sender.on;
}

- (void)joystickSprintChanged:(UISwitch *)sender {
    NCLRKeymap.shared.joystickSprint = sender.on;
}

- (void)sensitivityChanged:(UISlider *)slider {
    NCLRKeymap.shared.sensitivity = slider.value;
    self.sensitivityValue.text = [NSString stringWithFormat:@"%.1fx", slider.value];
}

- (void)iconLabelsChanged:(UISwitch *)sender {
    NCLRKeymap.shared.iconLabels = sender.on;
}

- (void)styleChanged:(UISegmentedControl *)control {
    NCLRKeymap.shared.buttonStyle = control.selectedSegmentIndex;
}

- (void)presetChanged:(UISegmentedControl *)control {
    NSArray<NSString *> *presets = @[@"fcl", @"classic", @"minimal"];
    NSInteger index = MAX(0, MIN((NSInteger)presets.count - 1, control.selectedSegmentIndex));
    [NCLRKeymap.shared applyPreset:presets[index]];
    [NCLRKeymap.shared save];
    for (NSString *key in self.visibilitySwitches) {
        self.visibilitySwitches[key].on = ![NCLRKeymap.shared isHidden:key];
    }
    [self.preview setNeedsLayout];
    [self.view layoutIfNeeded];
}

- (void)visibilityChanged:(UISwitch *)sender {
    NSArray<NSString *> *keys = [self controlKeys];
    if (sender.tag < 0 || sender.tag >= (NSInteger)keys.count) return;
    NSString *key = keys[sender.tag];
    [NCLRKeymap.shared setHidden:!sender.on forKey:key];
    [NCLRKeymap.shared save];
    UIButton *preview = self.previewButtons[key];
    preview.alpha = sender.on ? 1.0 : 0.22;
}

- (void)exportKeymap {
    [NCLRKeymap.shared save];
    NSURL *url = [NSURL fileURLWithPath:NCLRKeymap.shared.path];
    UIActivityViewController *share = [[UIActivityViewController alloc]
        initWithActivityItems:@[url] applicationActivities:nil];
    share.popoverPresentationController.sourceView = self.view;
    share.popoverPresentationController.sourceRect = CGRectMake(self.view.bounds.size.width / 2.0, 80.0, 1.0, 1.0);
    [self presentViewController:share animated:YES completion:nil];
}

- (void)importKeymap {
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initWithDocumentTypes:@[@"public.data"] inMode:UIDocumentPickerModeImport];
    picker.delegate = self;
    [self presentViewController:picker animated:YES completion:nil];
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller
    didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    NSURL *url = urls.firstObject;
    if (url == nil) return;
    BOOL scoped = [url startAccessingSecurityScopedResource];
    NSError *error = nil;
    NSData *data = [NSData dataWithContentsOfURL:url options:0 error:&error];
    if (scoped) [url stopAccessingSecurityScopedResource];
    BOOL valid = NCLRKeypadConfiguration(data) != nil;
    BOOL ok = valid && [data writeToFile:NCLRKeymap.shared.path options:NSDataWritingAtomic error:&error];
    if (ok) {
        [NCLRKeymap.shared load];
    }
    NSString *message = ok ? @"已导入，退出触控编辑再进入即可看到新布局。"
                           : (error.localizedDescription ?: @"请选择 keypad 布局 JSON。");
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:ok ? @"导入成功" : @"导入失败"
                                                                   message:message
                                                            preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)opacityChanged:(UISlider *)slider {
    self.opacityValue.text = [NSString stringWithFormat:@"%.0f%%", slider.value * 100.0];
}

- (void)modeChanged:(UISegmentedControl *)control {
}

- (void)dynamicChanged:(UISwitch *)sender {
}

- (void)virtualMouseChanged:(UISwitch *)sender {
    (void)sender;
    NCLRKeymap.shared.virtualMouse = self.virtualMouseSwitch.on;
    NCLRVirtualMouseMode = self.virtualMouseSwitch.on;
    [NCLRKeymap.shared save];
    // Take effect immediately instead of only on the next launch: the switch
    // is in the touch editor, which can be opened while a game is running in
    // another session of the same app on iPad.
    [NCLRVirtualMouse.shared refresh];
    if (NCLRHardwareInput.shared.running) {
        [NCLRHardwareInput.shared refreshDevices];
    }
}

- (void)editKeyboardOverlay {
    NCLRKeymap *keys = NCLRKeymap.shared;
    [keys.hiddenKeys removeObject:@"keyboard"];
    [keys.deletedKeys removeObject:@"keyboard"];
    if (keys.bindings[@"keyboard"] == nil) keys.bindings[@"keyboard"] = @"键盘";
    if (keys.positions[@"keyboard"] == nil) {
        keys.positions[@"keyboard"] = @{ @"x" : @0.66, @"y" : @0.12,
                                          @"size" : @0.075, @"width" : @0.075 };
    }
    [keys save];
    [self refreshPreviewButtons];
    [self selectKey:@"keyboard"];
    [self.preview setNeedsLayout];
    [self.view layoutIfNeeded];
    UIButton *button = self.previewButtons[@"keyboard"];
    if (button) {
        CGRect target = [button convertRect:button.bounds toView:self.scroll];
        [self.scroll scrollRectToVisible:CGRectInset(target, -20.0, -20.0) animated:YES];
    }
}

- (void)addKeyTapped {
    [NCLRKeyPickerController presentFrom:self title:@"添加触控键" onPick:^(NSString *picked) {
        NSString *keyId = [picked isEqualToString:@"键盘"] ? @"keyboard" : picked;
        NSString *label = [keyId isEqualToString:@"keyboard"] ? @"系统键盘" : picked;
        NSDictionary *before = [self keyLayoutSnapshot];
        NSInteger screen = self.layoutScreenControl.selectedSegmentIndex;
        NSString *selected = keyId;
        if (screen == 1 || screen == 2) {
            selected = [NCLRKeymap.shared addMenuKey:keyId label:label screen:screen];
        } else {
            [NCLRKeymap.shared addKey:keyId label:label];
        }
        [self pushUndo:before];
        [NCLRKeymap.shared save];
        [self refreshPreviewButtons];
        [self selectKey:selected];
    }];
}
- (void)editKey:(UIButton *)sender {
    NSArray<NSString *> *keys = @[@"move", @"jump", @"sneak", @"sprint", @"attack",
                                  @"use", @"inventory", @"chat", @"pause", @"settings",
                                  @"debug", @"perspective", @"offhand", @"shield", @"keyboard"];
    NSArray<NSString *> *names = @[@"移动摇杆", @"跳跃", @"潜行", @"冲刺", @"攻击",
                                   @"使用", @"背包", @"聊天", @"暂停", @"触控设置",
                                   @"调试", @"视角", @"副手", @"盾牌", @"系统键盘"];
    if (sender.tag < 0 || sender.tag >= (NSInteger)keys.count) {
        return;
    }
    NSString *key = keys[sender.tag];
    __weak UIButton *weakSender = sender;
    [NCLRKeyPickerController presentFrom:self title:names[sender.tag] onPick:^(NSString *picked) {
        NCLRKeymap.shared.bindings[key] = picked;
        [weakSender setTitle:picked forState:UIControlStateNormal];
    }];
}
- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    [UIView performWithoutAnimation:^{
        CGFloat height = self.view.bounds.size.height;
        self.previewHeight.constant = self.canvasFullscreen ? MAX(150.0, self.scroll.bounds.size.height - 110.0)
                                                            : MAX(170.0, MIN(410.0, height * 0.58));
        [self.view layoutIfNeeded];
    }];
}

- (BOOL)prefersStatusBarHidden {
    return YES;
}

- (BOOL)prefersHomeIndicatorAutoHidden {
    return YES;
}

- (CGRect)previewContentRect {
    if (!self.canvasFullscreen) return self.preview.bounds;
    return UIEdgeInsetsInsetRect(self.preview.bounds, UIEdgeInsetsMake(10.0, 10.0, 10.0, 10.0));
}

- (void)toggleCanvas {
    self.canvasFullscreen = !self.canvasFullscreen;
    for (UIView *view in self.stack.arrangedSubviews) {
        view.hidden = self.canvasFullscreen && view != self.editorWorkspace;
    }
    self.editorInspector.hidden = self.canvasFullscreen;
    if (self.canvasFullscreen) {
        self.inspectorWidth.active = NO;
        self.editorWorkspace.axis = UILayoutConstraintAxisVertical;
    }
    NSString *symbol = self.canvasFullscreen ? @"arrow.down.right.and.arrow.up.left" : @"arrow.up.left.and.arrow.down.right";
    [self.canvasClose setImage:[UIImage systemImageNamed:symbol] forState:UIControlStateNormal];
    self.canvasClose.accessibilityLabel = self.canvasFullscreen ? @"退出全屏" : @"全屏编辑";
    [self.preview setNeedsLayout];
    self.scroll.scrollEnabled = !self.canvasFullscreen;
    if (self.canvasFullscreen) [self.scroll setContentOffset:CGPointZero animated:NO];
    if (self.canvasFullscreen) {
        self.previewCard.backgroundColor = NCLRSurface();
        self.previewCard.layer.cornerRadius = 0.0;
        self.preview.backgroundColor = NCLRSunkenSurface();
        self.preview.layer.cornerRadius = 0.0;
        self.stackLeading.constant = 0.0;
        self.stackTrailing.constant = 0.0;
        self.previewHeight.constant = MAX(150.0, self.scroll.bounds.size.height - 110.0);
    } else {
        self.previewCard.backgroundColor = NCLRSurface();
        self.previewCard.layer.cornerRadius = 16.0;
        self.preview.backgroundColor = NCLRSunkenSurface();
        self.preview.layer.cornerRadius = 12.0;
        self.stackLeading.constant = 24.0;
        self.stackTrailing.constant = -24.0;
        self.previewHeight.constant = MAX(170.0, MIN(410.0, self.view.bounds.size.height * 0.58));
    }
    [self.preview setNeedsLayout];
    if (UIAccessibilityIsReduceMotionEnabled()) {
        [self.view layoutIfNeeded];
    } else {
        [UIView animateWithDuration:0.25 delay:0
                            options:UIViewAnimationOptionBeginFromCurrentState | UIViewAnimationOptionCurveEaseInOut
                         animations:^{ [self.view layoutIfNeeded]; } completion:nil];
    }
}
- (void)saveKeymap {
    NCLRKeymap.shared.buttonSize = self.sizeSlider.value;
    NCLRKeymap.shared.opacity = self.opacitySlider.value;
    NSInteger mode = MAX(0, MIN(3, self.modeControl.selectedSegmentIndex));
    NCLRKeymap.shared.touchMode = @[@"crosshair", @"tap", @"dpad", @"dpad"][mode];
    NCLRKeymap.shared.splitControls = mode == 3;
    NCLRKeymap.shared.dynamicJoystick = self.dynamicSwitch.on;
    NCLRKeymap.shared.virtualMouse = self.virtualMouseSwitch.on;
    NCLRVirtualMouseMode = self.virtualMouseSwitch.on;
    NCLRKeymap.shared.leftHanded = self.leftHandedSwitch.on;
    NCLRKeymap.shared.joystickSprint = self.joystickSprintSwitch.on;
    NCLRKeymap.shared.sensitivity = self.sensitivitySlider.value;
    NCLRKeymap.shared.joystickDeadzone = self.deadzoneSlider.value;
    NCLRKeymap.shared.sprintButton = self.sprintButtonSwitch.on;
    NCLRKeymap.shared.buttonStyle = self.styleControl.selectedSegmentIndex;
    NCLRKeymap.shared.iconLabels = self.iconLabelsSwitch.on;
    [NCLRKeymap.shared save];
    [NCLRVirtualMouse.shared refresh];
    if (NCLRHardwareInput.shared.running) {
        [NCLRHardwareInput.shared refreshDevices];
    }
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"已保存"
                                                                   message:[NSString stringWithFormat:
                                                                    @"触控界面已写入：\n%@", NCLRKeymap.shared.path]
                                                            preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)exitKeymap {
    [self dismissViewControllerAnimated:YES completion:nil];
}
@end

@interface NCLRKeypadPreview : UIView
@end

@implementation NCLRKeypadPreview
- (void)drawRect:(CGRect)rect {
    NCLRKeymap *layout = NCLRKeymap.shared;
    CGSize viewport = self.bounds.size;
    if (viewport.width <= 0 || viewport.height <= 0) return;
    BOOL dpad = [layout.touchMode isEqualToString:@"dpad"];
    BOOL crosshair = [layout.touchMode isEqualToString:@"crosshair"] || layout.splitControls;
    NSSet *movement = [NSSet setWithArray:@[@"forward", @"back", @"left", @"right"]];
    NSArray<NSString *> *keys = [layout.bindings.allKeys sortedArrayUsingSelector:@selector(compare:)];
    for (NSString *key in keys) {
        if ([movement containsObject:key] || NCLRIsMenuKey(key) ||
            [layout isHidden:key] || [layout.deletedKeys containsObject:key]) continue;
        if (!crosshair && ([key isEqualToString:@"attack"] || [key isEqualToString:@"use"])) continue;
        if ([key isEqualToString:@"sprint"] &&
            (dpad || !layout.sprintButton || layout.joystickSprint)) continue;

        NSDictionary *position = layout.positions[key];
        if (!position) continue;
        CGFloat unit = viewport.height * layout.buttonSize;
        CGFloat width = MIN(viewport.width, NCLRKeyWidthForPosition(position, key) * unit);
        CGFloat height = MIN(viewport.height, [position[@"size"] doubleValue] * unit);
        CGFloat x = [position[@"x"] doubleValue];
        if (layout.leftHanded) x = 1.0 - x;
        CGFloat left = MAX(0, MIN(viewport.width - width, x * viewport.width - width / 2));
        CGFloat top = MAX(0, MIN(viewport.height - height,
            [position[@"y"] doubleValue] * viewport.height - height / 2));
        CGRect button = CGRectMake(left, top, width, height);
        BOOL move = [key isEqualToString:@"move"];
        CGFloat radius = move && !dpad ? MIN(width, height) / 2 : MIN(6.0, height / 4);
        [[NCLRAccent() colorWithAlphaComponent:layout.opacity] setFill];
        [[UIBezierPath bezierPathWithRoundedRect:button cornerRadius:radius] fill];
        if (move) {
            UIImage *icon = [UIImage systemImageNamed:dpad ? @"dpad" : @"circle.circle"];
            UIImage *symbol = [icon imageWithTintColor:UIColor.whiteColor
                                        renderingMode:UIImageRenderingModeAlwaysOriginal];
            CGFloat size = MIN(width, height) * 0.55;
            [symbol drawInRect:CGRectMake(CGRectGetMidX(button) - size / 2,
                CGRectGetMidY(button) - size / 2, size, size)];
        } else if (width >= 8 && height >= 8) {
            NSString *binding = layout.bindings[key];
            NSString *title = [@{@"MouseLeft": @"左键", @"MouseRight": @"右键",
                @"MouseMiddle": @"中键", @"Space": @"空格"} objectForKey:binding] ?: binding;
            NSMutableParagraphStyle *paragraph = [[NSMutableParagraphStyle alloc] init];
            paragraph.alignment = NSTextAlignmentCenter;
            paragraph.lineBreakMode = NSLineBreakByTruncatingTail;
            UIFont *font = [UIFont systemFontOfSize:MIN(12.0, height * 0.62) weight:UIFontWeightSemibold];
            [title drawInRect:CGRectMake(left + 1, CGRectGetMidY(button) - font.lineHeight / 2,
                width - 2, font.lineHeight) withAttributes:@{
                    NSFontAttributeName: font, NSForegroundColorAttributeName: UIColor.whiteColor,
                    NSParagraphStyleAttributeName: paragraph
                }];
        }
    }
}
@end

@interface NCLRTouchPageController : NCLRPageController
@property (nonatomic, copy) NSString *controllerName;
@property (nonatomic, strong) NCLRTouchpadProfile *touchpad;
@property (nonatomic, strong) UISegmentedControl *controllerControl;
@property (nonatomic, strong) UISegmentedControl *movementControl;
@property (nonatomic, strong) UISegmentedControl *interactionControl;
@property (nonatomic, strong) NSMutableDictionary<NSString *, UISlider *> *touchpadOpacitySliders;
@property (nonatomic, strong) NSMutableDictionary<NSString *, UILabel *> *touchpadOpacityValues;
@property (nonatomic, strong) UISlider *touchSensitivitySlider;
@property (nonatomic, strong) UILabel *touchSensitivityValue;
@property (nonatomic, assign) CGFloat savedTouchSensitivity;
@property (nonatomic, strong) UIStackView *sensitivityOptions;
/// The opacity each scene had when it was last shown, so a failed save rolls
/// that scene back without touching the others.
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSNumber *> *savedSceneOpacities;
@property (nonatomic, strong) UIStackView *controllerOptions;
@property (nonatomic, strong) UIStackView *modeOptions;
@property (nonatomic, strong) UIStackView *touchWorkspace;
@property (nonatomic, strong) NSLayoutConstraint *controllerCardWidth;
@property (nonatomic, strong) UISegmentedControl *previewSceneControl;
@property (nonatomic, strong) UIView *previewSlot;
@property (nonatomic, strong) NSLayoutConstraint *previewHeightLimit;
@property (nonatomic, strong) UIView *layoutPreview;
@property (nonatomic, strong) UIStackView *touchpadOpacityOptions;
@end

@implementation NCLRTouchPageController

- (void)viewDidLoad {
    [super viewDidLoad];
    [self setupPage];
    UILabel *title = [self label:@"触控" size:28.0 weight:UIFontWeightBold
                           color:NCLRColor(1.0, 1.0, 1.0, 1.0)];
    title.accessibilityTraits |= UIAccessibilityTraitHeader;
    [self.stack addArrangedSubview:title];

    self.controllerControl = [self selectorWithItems:@[@"touchpad（推荐）", @"keypad"]
                                               label:@"触控控制器" action:@selector(controllerChanged:)];
    self.controllerControl.apportionsSegmentWidthsByContent = YES;
    self.movementControl = [self selectorWithItems:@[@"摇杆", @"十字键"]
                                             label:@"移动方式" action:@selector(touchpadModeChanged:)];
    self.interactionControl = [self selectorWithItems:@[@"准心", @"触摸"]
                                                label:@"交互方式" action:@selector(touchpadModeChanged:)];
    self.modeOptions = [[UIStackView alloc] initWithArrangedSubviews:@[
        [self selectorGroup:self.movementControl], [self selectorGroup:self.interactionControl]
    ]];
    self.modeOptions.axis = UILayoutConstraintAxisHorizontal;
    self.modeOptions.spacing = 12;
    self.modeOptions.distribution = UIStackViewDistributionFillEqually;
    self.controllerOptions = [[UIStackView alloc] initWithArrangedSubviews:@[
        [self selectorGroup:self.controllerControl]
    ]];
    self.controllerOptions.axis = UILayoutConstraintAxisVertical;
    self.controllerOptions.spacing = 10;
    UIView *controllerCard = [self touchCardWithContents:@[self.controllerOptions]];

    self.previewSlot = [[UIView alloc] init];
    self.previewSlot.translatesAutoresizingMaskIntoConstraints = NO;
    NSLayoutConstraint *aspect = [self.previewSlot.heightAnchor constraintEqualToAnchor:
        self.previewSlot.widthAnchor multiplier:9.0 / 16.0];
    aspect.priority = UILayoutPriorityDefaultHigh;
    self.previewHeightLimit = [self.previewSlot.heightAnchor constraintLessThanOrEqualToConstant:240.0];
    [NSLayoutConstraint activateConstraints:@[
        aspect,
        self.previewHeightLimit,
    ]];
    UILabel *previewTitle = [self label:@"当前布局" size:15.0 weight:UIFontWeightSemibold
                                 color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    UIButton *edit = [self button:@"编辑布局" action:@selector(openLayoutEditor) primary:YES];
    [edit.heightAnchor constraintGreaterThanOrEqualToConstant:44].active = YES;
    [edit.widthAnchor constraintGreaterThanOrEqualToConstant:108].active = YES;
    [edit setContentHuggingPriority:UILayoutPriorityRequired forAxis:UILayoutConstraintAxisHorizontal];
    UIStackView *previewHeader = [[UIStackView alloc] initWithArrangedSubviews:@[previewTitle, edit]];
    previewHeader.alignment = UIStackViewAlignmentCenter;
    previewHeader.spacing = 12;
    // One slider per scene: changing the menus cannot silently retarget the
    // in-game value, and every scene stays visible and editable on its own.
    self.touchpadOpacitySliders = [NSMutableDictionary dictionary];
    self.touchpadOpacityValues = [NSMutableDictionary dictionary];
    NSMutableArray<UIView *> *opacityOptions = [NSMutableArray array];
    [opacityOptions addObject:[self label:@"场景不透明度" size:14.0 weight:UIFontWeightSemibold
                                   color:NCLRColor(0.94, 0.94, 0.94, 1.0)]];
    NSArray<NSString *> *sceneTitles = NCLRTouchpadSceneTitles();
    NSArray<NSString *> *sceneIdentifiers = NCLRTouchpadSceneIdentifiers();
    for (NSUInteger index = 0; index < sceneIdentifiers.count; index++) {
        NSString *scene = sceneIdentifiers[index];
        UISlider *slider = [[UISlider alloc] init];
        slider.minimumValue = 0.15f;
        slider.maximumValue = 1.0f;
        slider.tag = (NSInteger)index;
        slider.accessibilityIdentifier = [NSString stringWithFormat:@"nclr.touchpad.opacity.%@", scene];
        slider.accessibilityLabel = [NSString stringWithFormat:@"%@触控不透明度",
                                      index < sceneTitles.count ? sceneTitles[index] : scene];
        slider.minimumTrackTintColor = NCLRColor(0.95, 0.95, 0.95, 1.0);
        [slider addTarget:self action:@selector(touchpadOpacityChanged:)
         forControlEvents:UIControlEventValueChanged];
        [slider addTarget:self action:@selector(commitTouchpadOpacity:)
         forControlEvents:UIControlEventTouchUpInside | UIControlEventTouchUpOutside];
        [slider.heightAnchor constraintGreaterThanOrEqualToConstant:44].active = YES;
        UILabel *value = [self label:@"100%" size:11.0 weight:UIFontWeightSemibold
                               color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
        value.textAlignment = NSTextAlignmentRight;
        value.accessibilityLabel = [NSString stringWithFormat:@"%@不透明度百分比",
                                     index < sceneTitles.count ? sceneTitles[index] : scene];
        [value.widthAnchor constraintEqualToConstant:48.0].active = YES;
        self.touchpadOpacitySliders[scene] = slider;
        self.touchpadOpacityValues[scene] = value;
        UILabel *title = [self label:index < sceneTitles.count ? sceneTitles[index] : scene
                                size:13.0 weight:UIFontWeightRegular
                               color:NCLRColor(0.78, 0.78, 0.78, 1.0)];
        title.isAccessibilityElement = NO;
        UIStackView *sliderRow = [[UIStackView alloc] initWithArrangedSubviews:@[slider, value]];
        sliderRow.axis = UILayoutConstraintAxisHorizontal;
        sliderRow.spacing = 10.0;
        sliderRow.alignment = UIStackViewAlignmentCenter;
        UIStackView *row = [[UIStackView alloc] initWithArrangedSubviews:@[title, sliderRow]];
        row.axis = UILayoutConstraintAxisVertical;
        row.spacing = 2;
        [opacityOptions addObject:row];
    }
    UIStackView *opacityGroup = [[UIStackView alloc] initWithArrangedSubviews:opacityOptions];
    opacityGroup.axis = UILayoutConstraintAxisVertical;
    opacityGroup.spacing = 6;
    self.touchpadOpacityOptions = opacityGroup;
    UILabel *sensitivityTitle = [self label:@"视角灵敏度" size:14.0 weight:UIFontWeightSemibold
                                      color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    sensitivityTitle.isAccessibilityElement = NO;
    self.touchSensitivitySlider = [[UISlider alloc] init];
    self.touchSensitivitySlider.minimumValue = 0.5f;
    self.touchSensitivitySlider.maximumValue = 2.0f;
    self.touchSensitivitySlider.accessibilityLabel = @"触控视角灵敏度";
    self.touchSensitivitySlider.accessibilityIdentifier = @"nclr.touch.sensitivity";
    self.touchSensitivitySlider.minimumTrackTintColor = NCLRColor(0.95, 0.95, 0.95, 1.0);
    [self.touchSensitivitySlider addTarget:self action:@selector(touchSensitivityChanged:)
                          forControlEvents:UIControlEventValueChanged];
    [self.touchSensitivitySlider addTarget:self action:@selector(commitTouchSensitivity:)
                          forControlEvents:UIControlEventTouchUpInside | UIControlEventTouchUpOutside];
    [self.touchSensitivitySlider.heightAnchor constraintGreaterThanOrEqualToConstant:44].active = YES;
    self.touchSensitivityValue = [self label:@"100%" size:11.0 weight:UIFontWeightSemibold
                                       color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    self.touchSensitivityValue.textAlignment = NSTextAlignmentRight;
    [self.touchSensitivityValue.widthAnchor constraintEqualToConstant:48.0].active = YES;
    UIStackView *sensitivityRow = [[UIStackView alloc] initWithArrangedSubviews:@[
        self.touchSensitivitySlider, self.touchSensitivityValue
    ]];
    sensitivityRow.axis = UILayoutConstraintAxisHorizontal;
    sensitivityRow.spacing = 10.0;
    sensitivityRow.alignment = UIStackViewAlignmentCenter;
    UILabel *sensitivityHint = [self label:@"拖动场景时的视角转速，可调 50%～200%；100% 为默认，调低更便于精细瞄准。"
                                      size:11.0 weight:UIFontWeightRegular
                                     color:NCLRColor(0.58, 0.58, 0.58, 1.0)];
    sensitivityHint.numberOfLines = 0;
    UIStackView *sensitivityOptions = [[UIStackView alloc] initWithArrangedSubviews:@[
        sensitivityTitle, sensitivityRow, sensitivityHint
    ]];
    sensitivityOptions.axis = UILayoutConstraintAxisVertical;
    sensitivityOptions.spacing = 4;
    self.sensitivityOptions = sensitivityOptions;
    [self.controllerOptions addArrangedSubview:sensitivityOptions];
    self.previewSceneControl = [self selectorWithItems:NCLRTouchpadSceneTitles()
                                                 label:@"预览场景" action:@selector(previewSceneChanged)];
    self.previewSceneControl.selectedSegmentIndex = 0;
    UIView *previewCard = [self touchCardWithContents:@[
        previewHeader, self.previewSceneControl, self.previewSlot, self.touchpadOpacityOptions
    ]];
    self.touchWorkspace = [[UIStackView alloc] initWithArrangedSubviews:@[controllerCard, previewCard]];
    self.touchWorkspace.axis = UILayoutConstraintAxisVertical;
    self.touchWorkspace.spacing = 12;
    self.controllerCardWidth = [controllerCard.widthAnchor constraintEqualToConstant:228];
    [self.stack addArrangedSubview:self.touchWorkspace];

    [self loadController:NCLRActiveTouchController()];
}

- (void)viewWillAppear:(BOOL)animated {
    [super viewWillAppear:animated];
    if (self.controllerName) [self updatePreview];
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    CGFloat width = CGRectGetWidth(self.view.bounds);
    CGFloat height = CGRectGetHeight(self.view.bounds);
    BOOL sideBySide = width >= 510 && height < 560;
    UILayoutConstraintAxis axis = sideBySide ? UILayoutConstraintAxisHorizontal : UILayoutConstraintAxisVertical;
    if (self.touchWorkspace.axis != axis) {
        self.controllerCardWidth.active = NO;
        self.touchWorkspace.axis = axis;
        self.touchWorkspace.alignment = sideBySide ? UIStackViewAlignmentTop : UIStackViewAlignmentFill;
        self.controllerCardWidth.active = sideBySide;
    }
    BOOL stackedOptions = sideBySide || width < 330;
    self.modeOptions.axis = stackedOptions ? UILayoutConstraintAxisVertical : UILayoutConstraintAxisHorizontal;
    self.modeOptions.distribution = stackedOptions ? UIStackViewDistributionFill : UIStackViewDistributionFillEqually;
    self.previewHeightLimit.constant = MAX(120.0, MIN(240.0, height * 0.48));
}

- (UISegmentedControl *)selectorWithItems:(NSArray<NSString *> *)items label:(NSString *)label action:(SEL)action {
    UISegmentedControl *control = [[UISegmentedControl alloc] initWithItems:items];
    control.accessibilityLabel = label;
    [control addTarget:self action:action forControlEvents:UIControlEventValueChanged];
    [control.heightAnchor constraintGreaterThanOrEqualToConstant:44].active = YES;
    return control;
}

- (UIStackView *)selectorGroup:(UISegmentedControl *)control {
    UILabel *caption = [self label:control.accessibilityLabel size:14.0 weight:UIFontWeightSemibold
                             color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    caption.isAccessibilityElement = NO;
    UIStackView *group = [[UIStackView alloc] initWithArrangedSubviews:@[caption, control]];
    group.axis = UILayoutConstraintAxisVertical;
    group.spacing = 5;
    return group;
}

- (UIView *)touchCardWithContents:(NSArray<UIView *> *)contents {
    UIView *card = [self card];
    UIStackView *body = [[UIStackView alloc] initWithArrangedSubviews:contents];
    body.axis = UILayoutConstraintAxisVertical;
    body.spacing = 10;
    body.translatesAutoresizingMaskIntoConstraints = NO;
    [card addSubview:body];
    [NSLayoutConstraint activateConstraints:@[
        [body.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:14],
        [body.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-14],
        [body.topAnchor constraintEqualToAnchor:card.topAnchor constant:12],
        [body.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-12],
    ]];
    return card;
}

- (void)loadController:(NSString *)name {
    if (self.touchpad && ![self saveTouchpadOpacity:NO]) return;
    if (![self saveTouchSensitivity:NO]) return;
    self.controllerName = name;
    BOOL isTouchpad = [name isEqualToString:@"touchpad"];
    if (isTouchpad) {
        self.touchpad = NCLRReadTouchpadProfile();
    } else {
        self.touchpad = nil;
        [NCLRKeymap.shared load];
    }
    self.controllerControl.selectedSegmentIndex = isTouchpad ? 0 : 1;
    if (isTouchpad && self.modeOptions.superview == nil) {
        // Keep the controller choices, movement options and sensitivity
        // together in the left card, above the slider.
        NSUInteger index = [self.controllerOptions.arrangedSubviews indexOfObject:self.sensitivityOptions];
        if (index == NSNotFound) index = self.controllerOptions.arrangedSubviews.count;
        [self.controllerOptions insertArrangedSubview:self.modeOptions atIndex:index];
    } else if (!isTouchpad) {
        [self.modeOptions removeFromSuperview];
    }
    [self syncTouchSensitivity];
    [self updatePreview];
}

- (void)syncTouchpadOpacity {
    if (!self.savedSceneOpacities) self.savedSceneOpacities = [NSMutableDictionary dictionary];
    for (NSString *scene in NCLRTouchpadSceneIdentifiers()) {
        CGFloat opacity = self.touchpad ? [self.touchpad opacityForScene:scene] : 1.0;
        self.savedSceneOpacities[scene] = @(opacity);
        UISlider *slider = self.touchpadOpacitySliders[scene];
        UILabel *value = self.touchpadOpacityValues[scene];
        if (!slider) continue;
        slider.value = opacity;
        NSString *text = [NSString stringWithFormat:@"%.0f%%", opacity * 100.0];
        slider.accessibilityValue = text;
        value.text = text;
    }
    self.touchpadOpacityOptions.hidden = self.touchpad == nil;
}

- (NSString *)opacitySceneForSlider:(UISlider *)slider {
    NSArray<NSString *> *scenes = NCLRTouchpadSceneIdentifiers();
    NSInteger index = slider.tag;
    return index >= 0 && index < (NSInteger)scenes.count ? scenes[index] : nil;
}

- (CGFloat)currentTouchSensitivity {
    if (self.touchpad) return self.touchpad.sensitivity;
    if ([self.controllerName isEqualToString:@"keypad"]) return NCLRKeymap.shared.sensitivity;
    return 1.0;
}

- (void)syncTouchSensitivity {
    CGFloat sensitivity = [self currentTouchSensitivity];
    self.savedTouchSensitivity = sensitivity;
    self.touchSensitivitySlider.value = sensitivity;
    self.touchSensitivitySlider.accessibilityValue = [NSString stringWithFormat:@"%.0f%%", sensitivity * 100.0];
    self.touchSensitivityValue.text = self.touchSensitivitySlider.accessibilityValue;
    self.sensitivityOptions.hidden = self.controllerName.length == 0;
}

- (void)touchSensitivityChanged:(UISlider *)sender {
    if (self.touchpad) {
        self.touchpad.sensitivity = sender.value;
    } else if ([self.controllerName isEqualToString:@"keypad"]) {
        NCLRKeymap.shared.sensitivity = sender.value;
    } else {
        return;
    }
    CGFloat sensitivity = [self currentTouchSensitivity];
    self.touchSensitivityValue.text = [NSString stringWithFormat:@"%.0f%%", sensitivity * 100.0];
    sender.accessibilityValue = self.touchSensitivityValue.text;
}

- (BOOL)saveTouchSensitivity:(BOOL)showError {
    if (self.controllerName.length == 0) return YES;
    if (fabs([self currentTouchSensitivity] - self.savedTouchSensitivity) < 0.0001) return YES;
    NSError *error = nil;
    BOOL saved;
    if (self.touchpad) {
        saved = [self.touchpad saveWithError:&error];
        if (!saved) self.touchpad.sensitivity = self.savedTouchSensitivity;
    } else {
        saved = [NCLRKeymap.shared saveWithError:&error];
        if (!saved) {
            NCLRKeymap.shared.sensitivity = self.savedTouchSensitivity;
            [NCLRKeymap.shared load];
        }
    }
    if (!saved) {
        [self syncTouchSensitivity];
        if (showError) [self showTouchError:error];
        return NO;
    }
    self.savedTouchSensitivity = [self currentTouchSensitivity];
    return YES;
}

- (void)commitTouchSensitivity:(UISlider *)sender {
    [self saveTouchSensitivity:YES];
}

- (void)touchpadOpacityChanged:(UISlider *)sender {
    if (!self.touchpad) return;
    NSString *scene = [self opacitySceneForSlider:sender];
    if (!scene) return;
    [self.touchpad setOpacity:sender.value forScene:scene];
    CGFloat opacity = [self.touchpad opacityForScene:scene];
    NSString *text = [NSString stringWithFormat:@"%.0f%%", opacity * 100.0];
    self.touchpadOpacityValues[scene].text = text;
    sender.accessibilityValue = text;
    // The canvas observes NCLRTouchpadChanged; redraw at once instead of
    // waiting for the view to be rebuilt.
    [self.layoutPreview setNeedsDisplay];
}

- (BOOL)saveTouchpadOpacity:(BOOL)showError {
    if (!self.touchpad) return YES;
    NSError *error = nil;
    BOOL changed = NO;
    for (NSString *scene in NCLRTouchpadSceneIdentifiers()) {
        NSNumber *saved = self.savedSceneOpacities[scene];
        if (saved && fabs([self.touchpad opacityForScene:scene] - saved.doubleValue) >= 0.0001) {
            changed = YES;
            break;
        }
    }
    if (!changed) return YES;
    if (![self.touchpad saveWithError:&error]) {
        for (NSString *scene in NCLRTouchpadSceneIdentifiers()) {
            NSNumber *saved = self.savedSceneOpacities[scene];
            if (saved) [self.touchpad setOpacity:saved.doubleValue forScene:scene];
        }
        [self syncTouchpadOpacity];
        [self.layoutPreview setNeedsDisplay];
        if (showError) [self showTouchError:error];
        return NO;
    }
    for (NSString *scene in NCLRTouchpadSceneIdentifiers()) {
        self.savedSceneOpacities[scene] = @([self.touchpad opacityForScene:scene]);
    }
    return YES;
}

- (void)commitTouchpadOpacity:(UISlider *)sender {
    [self saveTouchpadOpacity:YES];
}

- (void)viewWillDisappear:(BOOL)animated {
    [super viewWillDisappear:animated];
    [self saveTouchpadOpacity:NO];
    [self saveTouchSensitivity:NO];
}

- (void)previewSceneChanged {
    [self saveTouchpadOpacity:YES];
    [self updatePreview];
}

- (NSString *)currentPreviewScene {
    NSArray<NSString *> *scenes = NCLRTouchpadSceneIdentifiers();
    NSInteger index = self.previewSceneControl.selectedSegmentIndex;
    return index >= 0 && index < (NSInteger)scenes.count ? scenes[index] : scenes.firstObject;
}

- (void)updatePreview {
    self.previewSceneControl.hidden = self.touchpad == nil;
    [self.layoutPreview removeFromSuperview];
    UIView *preview;
    if (self.touchpad) {
        self.movementControl.selectedSegmentIndex = [self.touchpad.movement isEqualToString:@"joystick"] ? 0 : 1;
        self.interactionControl.selectedSegmentIndex = [self.touchpad.interaction isEqualToString:@"crosshair"] ? 0 : 1;
        [self syncTouchpadOpacity];
        preview = NCLRTouchpadPreview(self.touchpad, self.previewSceneControl.selectedSegmentIndex);
    } else {
        self.touchpadOpacityOptions.hidden = YES;
        preview = [[NCLRKeypadPreview alloc] init];
        preview.contentMode = UIViewContentModeRedraw;
        preview.backgroundColor = NCLRSunkenSurface();
        preview.isAccessibilityElement = YES;
        preview.accessibilityLabel = @"游戏内触控布局预览";
        preview.accessibilityTraits = UIAccessibilityTraitImage;
    }
    preview.userInteractionEnabled = NO;
    preview.backgroundColor = NCLRSunkenSurface();
    preview.layer.cornerRadius = 10;
    preview.clipsToBounds = YES;
    preview.translatesAutoresizingMaskIntoConstraints = NO;
    [self.previewSlot addSubview:preview];
    NSLayoutConstraint *width = [preview.widthAnchor constraintEqualToAnchor:preview.heightAnchor multiplier:16.0 / 9.0];
    width.priority = UILayoutPriorityDefaultHigh;
    [NSLayoutConstraint activateConstraints:@[
        [preview.centerXAnchor constraintEqualToAnchor:self.previewSlot.centerXAnchor],
        [preview.widthAnchor constraintLessThanOrEqualToAnchor:self.previewSlot.widthAnchor],
        [preview.topAnchor constraintEqualToAnchor:self.previewSlot.topAnchor],
        [preview.bottomAnchor constraintEqualToAnchor:self.previewSlot.bottomAnchor],
        width,
    ]];
    self.layoutPreview = preview;
}

- (void)showTouchError:(NSError *)error {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"无法保存触控布局"
        message:error.localizedDescription preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)controllerChanged:(UISegmentedControl *)sender {
    NSString *next = sender.selectedSegmentIndex == 0 ? @"touchpad" : @"keypad";
    if ([next isEqualToString:self.controllerName]) return;
    NSString *previous = self.controllerName;
    [self loadController:next];
    NSError *error = nil;
    BOOL saved = YES;
    if (self.touchpad && ![NSFileManager.defaultManager fileExistsAtPath:NCLRTouchpadPath()]) {
        saved = [self.touchpad saveWithError:&error];
    } else if (!self.touchpad && ![NSFileManager.defaultManager fileExistsAtPath:NCLRKeypadPath()]) {
        saved = [NCLRKeymap.shared saveWithError:&error];
    }
    if (!saved) {
        [self loadController:previous];
        [self showTouchError:error];
        return;
    }
    [NSUserDefaults.standardUserDefaults setObject:next forKey:NCLRTouchControllerPreference];
}

- (void)touchpadModeChanged:(UISegmentedControl *)sender {
    if (!self.touchpad) return;
    NSString *previousMovement = self.touchpad.movement;
    NSString *previousInteraction = self.touchpad.interaction;
    self.touchpad.movement = self.movementControl.selectedSegmentIndex == 0 ? @"joystick" : @"dpad";
    self.touchpad.interaction = self.interactionControl.selectedSegmentIndex == 0 ? @"crosshair" : @"touch";
    NSError *error = nil;
    if (![self.touchpad saveWithError:&error]) {
        self.touchpad.movement = previousMovement;
        self.touchpad.interaction = previousInteraction;
        [self updatePreview];
        [self showTouchError:error];
    }
}

- (void)openLayoutEditor {
    UIViewController *editor = self.touchpad
        ? [[NCLRTouchpadEditorController alloc] initWithProfile:self.touchpad]
        : [[NCLRKeymapController alloc] init];
    editor.view.tintColor = NCLRAccent();
    editor.modalPresentationStyle = UIModalPresentationFullScreen;
    [self presentViewController:editor animated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
}
@end

#pragma mark - Root

static NSString *NCLRSHA1Hex(NSData *data) {
    unsigned char digest[CC_SHA1_DIGEST_LENGTH];
    CC_SHA1(data.bytes, (CC_LONG)data.length, digest);
    NSMutableString *hex = [NSMutableString stringWithCapacity:CC_SHA1_DIGEST_LENGTH * 2];
    for (int i = 0; i < CC_SHA1_DIGEST_LENGTH; i++) [hex appendFormat:@"%02x", digest[i]];
    return hex;
}

// First-run downloads run on a background URLSession. The system keeps moving
// the bytes while the app is suspended or the screen is locked, and relaunches
// the app for the last events, so a locked iPad keeps downloading instead of
// stopping at the first suspension. Each task carries its destination and
// SHA-1 in its task description: that survives a relaunch, and the delegate
// can finish a file without the waiting code that asked for it.
static NSString *const NCLRBackgroundSessionIdentifier = @"dev.zrxmaxlnx.nclr.resources";

@interface NCLRBackgroundDownloads : NSObject <NSURLSessionDownloadDelegate>
@property (atomic, assign) BOOL cancelled;
@property (nonatomic, strong) NSURLSession *session;
@property (nonatomic, strong) NSMutableDictionary<NSString *, void (^)(NSData *, NSString *)> *waiters;
@property (nonatomic, copy) void (^backgroundCompletion)(void);
+ (instancetype)shared;
- (NSData *)downloadURL:(NSURL *)url
                 toPath:(NSString *)path
               expected:(NSString *)sha1
               received:(void (^)(unsigned long long bytes))received
                  error:(NSString **)error;
- (void)cancel;
- (void)handleEventsForBackgroundURLSession:(void (^)(void))completionHandler;
@end

@implementation NCLRBackgroundDownloads
+ (instancetype)shared {
    static NCLRBackgroundDownloads *downloads = nil;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ downloads = [[NCLRBackgroundDownloads alloc] init]; });
    return downloads;
}

- (instancetype)init {
    self = [super init];
    if (self) {
        _waiters = [NSMutableDictionary dictionary];
        NSURLSessionConfiguration *configuration =
            [NSURLSessionConfiguration backgroundSessionConfigurationWithIdentifier:
                NCLRBackgroundSessionIdentifier];
        configuration.sessionSendsLaunchEvents = YES;
        configuration.discretionary = NO;
        configuration.timeoutIntervalForRequest = 30.0;
        configuration.timeoutIntervalForResource = 900.0;
        _session = [NSURLSession sessionWithConfiguration:configuration
                                                 delegate:self
                                            delegateQueue:nil];
    }
    return self;
}

- (NSData *)downloadURL:(NSURL *)url
                 toPath:(NSString *)path
               expected:(NSString *)sha1
               received:(void (^)(unsigned long long))received
                  error:(NSString **)error {
    if (self.cancelled) {
        if (error) *error = @"下载已取消";
        return nil;
    }
    if (![url.scheme.lowercaseString isEqualToString:@"https"] || url.host.length == 0) {
        if (error) *error = @"下载地址无效";
        return nil;
    }
    NSDictionary *info = @{ @"path": path ?: @"", @"sha1": sha1 ?: @"" };
    NSData *infoData = [NSJSONSerialization dataWithJSONObject:info options:0 error:nil];
    NSString *description = infoData ? [[NSString alloc] initWithData:infoData
                                                             encoding:NSUTF8StringEncoding] : nil;
    NSString *failure = @"无响应";
    for (int attempt = 0; attempt < 3; attempt++) {
        if (self.cancelled) break;
        __block NSData *result = nil;
        __block NSString *attemptError = nil;
        dispatch_semaphore_t finished = dispatch_semaphore_create(0);
        NSURLSessionDownloadTask *task = [self.session downloadTaskWithURL:url];
        task.taskDescription = description;
        @synchronized (self.waiters) {
            self.waiters[description ?: @""] = ^(NSData *data, NSString *problem) {
                result = data;
                attemptError = problem;
                dispatch_semaphore_signal(finished);
            };
        }
        [task resume];
        while (dispatch_semaphore_wait(finished,
                dispatch_time(DISPATCH_TIME_NOW, 120 * NSEC_PER_MSEC))) {
            if (received) received((unsigned long long)MAX(0, task.countOfBytesReceived));
            if (self.cancelled) {
                [task cancel];
                break;
            }
        }
        @synchronized (self.waiters) {
            [self.waiters removeObjectForKey:description ?: @""];
        }
        if (result != nil) return result;
        if (attemptError.length) failure = attemptError;
        if (self.cancelled) break;
    }
    if (error) *error = self.cancelled ? @"下载已取消"
        : [NSString stringWithFormat:@"下载失败：%@（%@）", url.lastPathComponent, failure];
    return nil;
}

- (void)cancel {
    self.cancelled = YES;
    [self.session getTasksWithCompletionHandler:
        ^(NSArray<NSURLSessionDataTask *> *dataTasks,
          NSArray<NSURLSessionUploadTask *> *uploadTasks,
          NSArray<NSURLSessionDownloadTask *> *downloadTasks) {
        for (NSURLSessionTask *task in downloadTasks) [task cancel];
    }];
}

- (void)handleEventsForBackgroundURLSession:(void (^)(void))completionHandler {
    self.backgroundCompletion = completionHandler;
}

- (void)URLSession:(NSURLSession *)session
      downloadTask:(NSURLSessionDownloadTask *)downloadTask
      didFinishDownloadingToURL:(NSURL *)location {
    NSDictionary *info = nil;
    NSString *description = downloadTask.taskDescription;
    if (description.length) {
        id json = [NSJSONSerialization JSONObjectWithData:
            [description dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
        if ([json isKindOfClass:NSDictionary.class]) info = json;
    }
    NSString *destination = NCLRString(info[@"path"]);
    NSString *expected = NCLRString(info[@"sha1"]);
    NSData *data = [NSData dataWithContentsOfURL:location
                                         options:NSDataReadingMappedIfSafe
                                           error:nil];
    NSString *problem = nil;
    if (data == nil) {
        problem = @"下载文件不可读";
    } else if (expected.length && ![NCLRSHA1Hex(data) isEqualToString:expected]) {
        problem = @"下载文件 SHA-1 校验失败";
    } else if (destination.length) {
        NCLRCreateDirectory([destination stringByDeletingLastPathComponent]);
        if (![data writeToFile:destination atomically:YES]) {
            problem = @"无法写入下载文件";
        }
    }
    @synchronized (self.waiters) {
        void (^waiter)(NSData *, NSString *) = self.waiters[description ?: @""];
        if (waiter) {
            [self.waiters removeObjectForKey:description ?: @""];
            waiter(problem ? nil : data, problem);
        }
    }
}

- (void)URLSession:(NSURLSession *)session
              task:(NSURLSessionTask *)task
didCompleteWithError:(NSError *)error {
    if (error == nil) return;
    NSString *description = task.taskDescription ?: @"";
    @synchronized (self.waiters) {
        void (^waiter)(NSData *, NSString *) = self.waiters[description];
        if (waiter) {
            [self.waiters removeObjectForKey:description];
            waiter(nil, error.localizedDescription ?: @"下载中断");
        }
    }
}

- (void)URLSessionDidFinishEventsForBackgroundURLSession:(NSURLSession *)session {
    void (^handler)(void) = self.backgroundCompletion;
    self.backgroundCompletion = nil;
    if (handler) dispatch_async(dispatch_get_main_queue(), handler);
}
@end

/// First-run resource preparation: official jar and assets in, hzr-device out.
/// Runs on a background queue; progress strings go back to the main queue.
@implementation NCLRResourcePreparer {
    dispatch_queue_t _queue;
}
+ (instancetype)shared {
    static NCLRResourcePreparer *shared = nil;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ shared = [[NCLRResourcePreparer alloc] init]; });
    return shared;
}
- (instancetype)init {
    self = [super init];
    if (self) _queue = dispatch_queue_create("dev.zrxmaxlnx.nclr.prepare", DISPATCH_QUEUE_SERIAL);
    return self;
}
- (void)cancel {
    if (!self.preparing || !self.cancellable || self.cancelRequested) return;
    @synchronized (self) {
        self.cancelRequested = YES;
        [[NCLRBackgroundDownloads shared] cancel];
        [self.downloadSession invalidateAndCancel];
    }
}

- (NSData *)download:(NSString *)url error:(NSString **)error {
    return [self download:url error:error received:nil];
}

- (NSData *)download:(NSString *)url error:(NSString **)error
             received:(void (^)(unsigned long long bytes))received {
    NSURL *address = [NSURL URLWithString:url];
    if (![address.scheme.lowercaseString isEqualToString:@"https"] || address.host.length == 0) {
        if (error) *error = @"下载地址无效";
        return nil;
    }
    __block NSString *failure = @"无响应";
    for (int attempt = 0; attempt < 3 && !self.cancelRequested; attempt++) {
        dispatch_semaphore_t finished = dispatch_semaphore_create(0);
        __block NSData *result = nil;
        NSURLSessionDataTask *task = nil;
        @synchronized (self) {
            if (self.cancelRequested) break;
            task = [self.downloadSession dataTaskWithURL:address
                completionHandler:^(NSData *data, NSURLResponse *response, NSError *networkError) {
                    NSInteger status = [(NSHTTPURLResponse *)response statusCode];
                    if (networkError == nil && status == 200) result = data;
                    else failure = networkError.localizedDescription ?: [NSString stringWithFormat:@"HTTP %ld", (long)status];
                    dispatch_semaphore_signal(finished);
                }];
            [task resume];
        }
        if (task == nil) break;
        if (received) {
            while (dispatch_semaphore_wait(finished, dispatch_time(DISPATCH_TIME_NOW, 120 * NSEC_PER_MSEC))) {
                received((unsigned long long)MAX(0, task.countOfBytesReceived));
            }
        } else {
            dispatch_semaphore_wait(finished, DISPATCH_TIME_FOREVER);
        }
        if (!self.cancelRequested && result != nil) return result;
        if (received) received(0);
    }
    if (error) *error = self.cancelRequested ? @"下载已取消"
        : [NSString stringWithFormat:@"下载失败：%@（%@）", address.lastPathComponent, failure];
    return nil;
}

- (NSData *)verifiedFile:(NSString *)path metadata:(NSDictionary *)metadata error:(NSString **)error {
    NSData *data = [NSData dataWithContentsOfFile:path options:NSDataReadingMappedIfSafe error:nil];
    NSString *hash = metadata[@"sha1"];
    if (data != nil && [NCLRSHA1Hex(data) isEqualToString:hash]) return data;
    NSString *urlString = NCLRString(metadata[@"url"]);
    NSURL *url = urlString.length ? [NSURL URLWithString:urlString] : nil;
    if (url == nil) {
        if (error) *error = @"下载地址无效";
        return nil;
    }
    // The background downloader verifies the SHA-1 and writes the file itself,
    // so the transfer keeps going while the app is suspended.
    data = [[NCLRBackgroundDownloads shared] downloadURL:url
                                                  toPath:path
                                                expected:hash
                                                received:nil
                                                   error:error];
    return data;
}

- (void)prepareWithProgress:(void (^)(NSString *))progress
                 completion:(void (^)(NSString *))completion {
    if (self.preparing) return;
    self.preparing = YES;
    // Generating the tables from the jar takes minutes on a phone; a locked
    // screen would suspend the app and stall it, so keep the display awake.
    UIApplication.sharedApplication.idleTimerDisabled = YES;
    self.cancellable = YES;
    self.cancelRequested = NO;
    [NCLRBackgroundDownloads shared].cancelled = NO;
    self.progressValue = 0;
    self.lastLine = @"准备游戏资源";
    NSURLSessionConfiguration *configuration = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    configuration.URLCache = nil;
    configuration.timeoutIntervalForRequest = 20;
    configuration.timeoutIntervalForResource = 180;
    // One asset host (resources.download.minecraft.net) serves every object, so
    // the per-host connection limit has to follow the concurrency setting.
    configuration.HTTPMaximumConnectionsPerHost = NCLRResourceDownloadConcurrency();
    self.downloadSession = [NSURLSession sessionWithConfiguration:configuration];

    dispatch_async(_queue, ^{
        void (^finish)(NSString *) = ^(NSString *error) {
            @synchronized (self) {
                if (!self.cancelRequested) [self.downloadSession finishTasksAndInvalidate];
                self.downloadSession = nil;
            }
            dispatch_async(dispatch_get_main_queue(), ^{
                NSString *result = self.cancelRequested ? @"下载已取消" : error;
                UIApplication.sharedApplication.idleTimerDisabled = NO;
                self.cancellable = NO;
                self.preparing = NO;
                self.lastLine = result ?: @"资源准备完成";
                if (!result) self.progressValue = 1.0;
                [[NSNotificationCenter defaultCenter] postNotificationName:NCLRPrepareFinishedNotification
                                                                    object:self userInfo:@{@"status": self.lastLine}];
                if (completion) completion(result);
            });
        };
        void (^report)(NSString *, float) = ^(NSString *line, float value) {
            dispatch_async(dispatch_get_main_queue(), ^{
                if (self.cancelRequested) return;
                self.lastLine = line;
                self.progressValue = value;
                [[NSNotificationCenter defaultCenter] postNotificationName:NCLRPrepareProgressNotification
                                                                    object:self userInfo:@{@"line": line}];
                if (progress) progress(line);
            });
        };
        NSString *cache = [NCLRDocuments() stringByAppendingPathComponent:@".nclr-cache"];
        NSString *jarPath = [cache stringByAppendingPathComponent:@"client.jar"];
        NSString *indexPath = [cache stringByAppendingPathComponent:@"index.json"];
        NSString *objects = [cache stringByAppendingPathComponent:@"objects"];
        NSString *out = [NCLRDocuments() stringByAppendingPathComponent:@"horizon-client/26.3"];
        NCLRCreateDirectory(cache);
        NCLRCreateDirectory(objects);
        NSString *error = nil;

        report(@"读取 Mojang 版本清单…", 0.01);
        NSData *manifestData = [self download:@"https://piston-meta.mojang.com/mc/game/version_manifest_v2.json" error:&error];
        if (manifestData == nil) { finish(error); return; }
        id manifest = [NSJSONSerialization JSONObjectWithData:manifestData options:0 error:nil];
        id versions = [manifest isKindOfClass:NSDictionary.class] ? manifest[@"versions"] : nil;
        if (![versions isKindOfClass:NSArray.class]) { finish(@"Mojang 版本清单格式无效"); return; }
        NSString *versionURL = nil;
        for (id version in versions) {
            if ([version isKindOfClass:NSDictionary.class] &&
                [NCLRString(version[@"id"]) isEqualToString:@"26.3"]) {
                versionURL = NCLRString(version[@"url"]);
                break;
            }
        }
        if (versionURL == nil) { finish(@"Mojang 清单里没有 26.3"); return; }

        report(@"读取 26.3 版本信息…", 0.02);
        NSData *versionData = [self download:versionURL error:&error];
        if (versionData == nil) { finish(error); return; }
        id version = [NSJSONSerialization JSONObjectWithData:versionData options:0 error:nil];
        id downloads = [version isKindOfClass:NSDictionary.class] ? version[@"downloads"] : nil;
        id client = [downloads isKindOfClass:NSDictionary.class] ? downloads[@"client"] : nil;
        id assets = [version isKindOfClass:NSDictionary.class] ? version[@"assetIndex"] : nil;
        if (![client isKindOfClass:NSDictionary.class] || ![assets isKindOfClass:NSDictionary.class] ||
            !NCLRString(client[@"url"]) || !NCLRString(assets[@"url"]) ||
            !NCLRString(client[@"sha1"]) || !NCLRString(assets[@"sha1"])) {
            finish(@"版本信息缺少有效的 client/assetIndex");
            return;
        }

        report(@"检查 client.jar…", 0.03);
        if ([self verifiedFile:jarPath metadata:client error:&error] == nil) { finish(error); return; }

        report(@"检查资源索引…", 0.04);
        NSData *indexData = [self verifiedFile:indexPath metadata:assets error:&error];
        if (indexData == nil) { finish(error); return; }
        id index = [NSJSONSerialization JSONObjectWithData:indexData options:0 error:nil];
        NSDictionary *objectsMap = [index isKindOfClass:NSDictionary.class] ? index[@"objects"] : nil;
        if (![objectsMap isKindOfClass:NSDictionary.class] || objectsMap.count == 0) {
            finish(@"资源索引缺少资源列表");
            return;
        }
        NSArray<NSString *> *names = [objectsMap.allKeys sortedArrayUsingSelector:@selector(compare:)];
        NSMutableDictionary<NSString *, NSNumber *> *sizes = [NSMutableDictionary dictionary];
        NSCharacterSet *invalidHashCharacters = [[NSCharacterSet characterSetWithCharactersInString:@"0123456789abcdef"] invertedSet];
        for (NSString *name in names) {
            id object = objectsMap[name];
            NSString *hash = [object isKindOfClass:NSDictionary.class] ? NCLRString(object[@"hash"]) : nil;
            NSNumber *size = hash ? object[@"size"] : nil;
            if (hash.length != 40 || [hash rangeOfCharacterFromSet:invalidHashCharacters].location != NSNotFound ||
                ![size isKindOfClass:NSNumber.class] || size.longLongValue < 0 ||
                (sizes[hash] && ![sizes[hash] isEqualToNumber:size])) {
                finish(@"资源索引中的校验值或文件大小无效");
                return;
            }
            sizes[hash] = size;
        }

        NSOperationQueue *assetQueue = [[NSOperationQueue alloc] init];
        assetQueue.maxConcurrentOperationCount = NCLRResourceDownloadConcurrency();
        NSMutableArray<NSString *> *pending = [NSMutableArray array];
        unsigned long long totalBytes = 0;
        unsigned long long cachedBytes = 0;
        report(@"校验本地资源缓存…", 0.05);
        for (NSString *hash in sizes) {
            @autoreleasepool {
                if (self.cancelRequested) { finish(@"下载已取消"); return; }
                unsigned long long size = sizes[hash].unsignedLongLongValue;
                totalBytes += size;
                NSString *file = [[objects stringByAppendingPathComponent:[hash substringToIndex:2]]
                                  stringByAppendingPathComponent:hash];
                NSData *cached = [NSData dataWithContentsOfFile:file options:NSDataReadingMappedIfSafe error:nil];
                if (cached && cached.length == size && [NCLRSHA1Hex(cached) isEqualToString:hash]) cachedBytes += size;
                else [pending addObject:hash];
            }
        }

        NSLock *state = [[NSLock alloc] init];
        __block NSUInteger done = sizes.count - pending.count;
        __block unsigned long long transferred = 0;
        NSMutableDictionary<NSString *, NSNumber *> *inFlight = [NSMutableDictionary dictionary];
        __block NSTimeInterval lastUpdate = 0;
        __block NSString *assetError = nil;
        NSTimeInterval started = NSProcessInfo.processInfo.systemUptime;
        unsigned long long expectedBytes = totalBytes;
        unsigned long long bytesOnDisk = cachedBytes;
        void (^reportAssets)(NSTimeInterval) = ^(NSTimeInterval now) {
            unsigned long long currentBytes = transferred;
            for (NSNumber *bytes in inFlight.objectEnumerator) currentBytes += bytes.unsignedLongLongValue;
            float fraction = expectedBytes ? (double)(bytesOnDisk + currentBytes) / expectedBytes : (double)done / sizes.count;
            NSString *speed = [NSByteCountFormatter stringFromByteCount:currentBytes / MAX(0.25, now - started)
                                                             countStyle:NSByteCountFormatterCountStyleFile];
            report([NSString stringWithFormat:@"下载资源 %lu/%lu · %@/s · %d%%",
                    (unsigned long)done, (unsigned long)sizes.count, speed, (int)(100 * fraction)],
                   0.05 + 0.85 * fraction);
        };
        reportAssets(started);
        for (NSString *hash in pending) {
            [assetQueue addOperationWithBlock:^{
                @autoreleasepool {
                    [state lock];
                    BOOL stopped = assetError != nil || self.cancelRequested;
                    [state unlock];
                    if (stopped) return;

                    NSString *prefix = [hash substringToIndex:2];
                    NSString *folder = [objects stringByAppendingPathComponent:prefix];
                    NCLRCreateDirectory(folder);
                    NSString *file = [folder stringByAppendingPathComponent:hash];
                    NSString *url = [NSString stringWithFormat:@"https://resources.download.minecraft.net/%@/%@", prefix, hash];
                    NSString *oneError = nil;
                    NSData *data = [[NCLRBackgroundDownloads shared]
                        downloadURL:[NSURL URLWithString:url]
                             toPath:file
                           expected:hash
                           received:^(unsigned long long bytes) {
                        [state lock];
                        inFlight[hash] = @(MIN(bytes, sizes[hash].unsignedLongLongValue));
                        NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
                        if (!assetError && now - lastUpdate >= 0.12) {
                            lastUpdate = now;
                            reportAssets(now);
                        }
                        [state unlock];
                    } error:&oneError];
                    if (self.cancelRequested) return;
                    if (data == nil) {
                        oneError = oneError ?: [NSString stringWithFormat:@"资源下载失败：%@", hash];
                    }

                    [state lock];
                    [inFlight removeObjectForKey:hash];
                    if (oneError) {
                        if (!assetError) assetError = oneError;
                    } else if (!assetError) {
                        done++;
                        transferred += data.length;
                        NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
                        if (now - lastUpdate >= 0.12 || done == sizes.count) {
                            lastUpdate = now;
                            reportAssets(now);
                        }
                    }
                    [state unlock];
                }
            }];
        }
        [assetQueue waitUntilAllOperationsAreFinished];
        if (self.cancelRequested) { finish(@"下载已取消"); return; }
        if (assetError) { finish(assetError); return; }

        dispatch_sync(dispatch_get_main_queue(), ^{ self.cancellable = NO; });
        if (self.cancelRequested) { finish(@"下载已取消"); return; }

        // Every table is generated from the player's own client.jar, so the
        // app ships no Mojang-derived data.
        report(@"生成并组装游戏资源…", 0.90);
        NSString *destination = out;
        out = [out stringByAppendingString:@".preparing"];
        NSFileManager *files = NSFileManager.defaultManager;
        NSError *cleanupError = nil;
        if ([files fileExistsAtPath:out] && ![files removeItemAtPath:out error:&cleanupError]) {
            finish(cleanupError.localizedDescription);
            return;
        }
        NCLRCreateDirectory([out stringByDeletingLastPathComponent]);
        const char *message = horizon_ios_assemble_from_jar(jarPath.UTF8String,
                                                           indexPath.UTF8String,
                                                           objects.UTF8String,
                                                           out.UTF8String);
        if (message != NULL) {
            finish([NSString stringWithUTF8String:message]);
            return;
        }
        // hzr-device assembles models/data but not the optional 360 MB sound
        // store; copy the official sounds into the finished tree as well.
        report(@"复制原版音效…", 0.96);
        NSString *soundRoot = [out stringByAppendingPathComponent:@"assets/minecraft"];
        for (NSString *name in names) {
            NSString *dest = nil;
            if ([name isEqualToString:@"minecraft/sounds.json"]) {
                dest = [soundRoot stringByAppendingPathComponent:@"sounds.json"];
            } else if ([name hasPrefix:@"minecraft/sounds/"]) {
                dest = [soundRoot stringByAppendingPathComponent:
                        [name substringFromIndex:@"minecraft/".length]];
            } else {
                continue;
            }
            NCLRCreateDirectory([dest stringByDeletingLastPathComponent]);
            if ([[NSFileManager defaultManager] fileExistsAtPath:dest]) continue;
            NSString *hash = objectsMap[name][@"hash"];
            NSString *source = [[objects stringByAppendingPathComponent:[hash substringToIndex:2]]
                                stringByAppendingPathComponent:hash];
            NSError *copyError = nil;
            if (![[NSFileManager defaultManager] copyItemAtPath:source toPath:dest error:&copyError]) {
                finish(copyError.localizedDescription);
                return;
            }
        }
        if (![[NSFileManager defaultManager] fileExistsAtPath:
                [out stringByAppendingPathComponent:@"horizon-resources.json"]]) {
            finish(@"组装完成但资源清单不存在");
            return;
        }
        if (![files fileExistsAtPath:[soundRoot stringByAppendingPathComponent:@"sounds.json"]] ||
            ![files fileExistsAtPath:[soundRoot stringByAppendingPathComponent:@"sounds"]]) {
            finish(@"原版音效资源缺失，无法完成安装");
            return;
        }
        NSError *publishError = nil;
        if ([files fileExistsAtPath:destination] &&
            ![files removeItemAtPath:destination error:&publishError]) {
            finish(publishError.localizedDescription);
            return;
        }
        if (![files moveItemAtPath:out toPath:destination error:&publishError]) {
            finish(publishError.localizedDescription);
            return;
        }
        finish(nil);
    });
}

@end

static CGFloat NCLRSmoothstep(CGFloat x) {
    x = MAX(0.0, MIN(1.0, x));
    return x * x * (3.0 - 2.0 * x);
}

static CIContext *NCLRTransitionCIContext(void) {
    static CIContext *context;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        context = [CIContext contextWithOptions:@{
            kCIContextUseSoftwareRenderer : @NO,
        }];
    });
    return context;
}

@interface NCLRPageTransitionCoordinator : NSObject
@property (nonatomic, weak) UIView *containerView;
@property (nonatomic, strong) UIImageView *snapshotView;
@property (nonatomic, strong) UIImage *sourceImage;
@property (nonatomic, strong) CIImage *sourceCIImage;
@property (nonatomic, strong) CIContext *context;
@property (nonatomic, strong) CIFilter *clampFilter;
@property (nonatomic, strong) CIFilter *blurFilter;
@property (nonatomic, strong) CADisplayLink *displayLink;
@property (nonatomic, assign) CFTimeInterval startedAt;
@property (nonatomic, assign) NSInteger direction;
@property (nonatomic, assign) BOOL active;
- (instancetype)initWithContainerView:(UIView *)containerView;
- (UIImage *)captureSnapshotFromView:(UIView *)rootView;
- (BOOL)installSnapshot:(UIImage *)image;
- (void)startBlur;
- (void)cancel;
- (void)updateSnapshotFrame;
@end

@implementation NCLRPageTransitionCoordinator

- (instancetype)initWithContainerView:(UIView *)containerView {
    self = [super init];
    if (self) {
        _containerView = containerView;
        _context = NCLRTransitionCIContext();
    }
    return self;
}

- (UIImage *)captureSnapshotFromView:(UIView *)rootView {
    UIView *container = self.containerView;
    if (rootView == nil || container == nil || container.bounds.size.width <= 0.0 ||
        container.bounds.size.height <= 0.0) {
        return nil;
    }
    [rootView layoutIfNeeded];
    CGRect rect = [container convertRect:container.bounds toView:rootView];
    UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat defaultFormat];
    format.scale = 1.0;
    format.opaque = YES;
    UIGraphicsImageRenderer *renderer = [[UIGraphicsImageRenderer alloc]
        initWithSize:container.bounds.size format:format];
    return [renderer imageWithActions:^(UIGraphicsImageRendererContext *rendererContext) {
        CGContextRef context = rendererContext.CGContext;
        CGContextSaveGState(context);
        CGContextTranslateCTM(context, -CGRectGetMinX(rect), -CGRectGetMinY(rect));
        [rootView drawViewHierarchyInRect:rootView.bounds afterScreenUpdates:NO];
        CGContextRestoreGState(context);
    }];
}

- (BOOL)installSnapshot:(UIImage *)image {
    UIView *container = self.containerView;
    if (container == nil || image.CGImage == nil || self.context == nil) {
        return NO;
    }
    CIFilter *clamp = [CIFilter filterWithName:@"CIAffineClamp"];
    CIFilter *blur = [CIFilter filterWithName:@"CIGaussianBlur"];
    CIImage *source = [CIImage imageWithCGImage:image.CGImage];
    if (clamp == nil || blur == nil || source == nil) {
        return NO;
    }

    self.sourceImage = image;
    self.sourceCIImage = source;
    self.clampFilter = clamp;
    self.blurFilter = blur;
    self.snapshotView = [[UIImageView alloc] initWithImage:image];
    self.snapshotView.userInteractionEnabled = NO;
    self.snapshotView.contentMode = UIViewContentModeScaleToFill;
    self.snapshotView.clipsToBounds = YES;
    self.snapshotView.translatesAutoresizingMaskIntoConstraints = YES;
    self.snapshotView.frame = container.bounds;
    self.snapshotView.autoresizingMask = UIViewAutoresizingFlexibleWidth |
                                          UIViewAutoresizingFlexibleHeight;
    [container addSubview:self.snapshotView];
    self.active = YES;
    return YES;
}

- (void)startBlur {
    if (!self.active || self.snapshotView == nil || self.sourceCIImage == nil) {
        return;
    }
    self.startedAt = CACurrentMediaTime();
    self.displayLink = [CADisplayLink displayLinkWithTarget:self selector:@selector(displayLinkTick:)];
    if (@available(iOS 10.0, *)) {
        self.displayLink.preferredFramesPerSecond = 60;
    }
    [self.displayLink addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
}

- (void)displayLinkTick:(CADisplayLink *)displayLink {
    if (!self.active || self.snapshotView == nil || self.containerView == nil) {
        [self cancel];
        return;
    }
    CGFloat progress = (CGFloat)((CACurrentMediaTime() - self.startedAt) / 0.216);
    progress = MAX(0.0, MIN(1.0, progress));
    CGFloat radius = 0.0;
    if (progress <= 0.45) {
        radius = 16.0 * NCLRSmoothstep(progress / 0.45);
    } else {
        radius = 16.0 * (1.0 - NCLRSmoothstep((progress - 0.45) / 0.55));
    }
    CGFloat alpha = progress <= 0.28
        ? 1.0
        : 1.0 - NCLRSmoothstep((progress - 0.28) / 0.72);
    CGFloat drift = 22.0 * progress * (self.direction >= 0 ? -1.0 : 1.0);
    CGFloat height = MAX(CGRectGetHeight(self.containerView.bounds), 1.0);
    CGFloat verticalScale = 1.0 + (44.0 * progress / height);
    CGAffineTransform scale = CGAffineTransformMakeScale(1.0, verticalScale);
    self.snapshotView.transform = CGAffineTransformConcat(CGAffineTransformMakeTranslation(0.0, drift), scale);
    self.snapshotView.alpha = alpha;

    BOOL rendered = YES;
    if (radius < 0.05) {
        self.snapshotView.image = self.sourceImage;
        self.snapshotView.layer.contents = nil;
    } else {
        [self.clampFilter setValue:self.sourceCIImage forKey:kCIInputImageKey];
        [self.clampFilter setValue:[NSValue valueWithCGAffineTransform:CGAffineTransformIdentity]
                            forKey:kCIInputTransformKey];
        CIImage *clamped = self.clampFilter.outputImage;
        [self.blurFilter setValue:clamped forKey:kCIInputImageKey];
        [self.blurFilter setValue:@(radius) forKey:kCIInputRadiusKey];
        CIImage *blurred = self.blurFilter.outputImage;
        CGImageRef renderedImage = blurred == nil
            ? NULL
            : [self.context createCGImage:blurred fromRect:self.sourceCIImage.extent];
        if (renderedImage == NULL) {
            rendered = NO;
        } else {
            self.snapshotView.image = nil;
            self.snapshotView.layer.contents = (__bridge id)renderedImage;
            CGImageRelease(renderedImage);
        }
    }
    if (!rendered || progress >= 1.0) {
        [self cancel];
    }
}

- (void)updateSnapshotFrame {
    if (self.snapshotView != nil && self.containerView != nil) {
        self.snapshotView.frame = self.containerView.bounds;
    }
}

- (void)cancel {
    [self.displayLink invalidate];
    self.displayLink = nil;
    self.active = NO;
    self.snapshotView.layer.contents = nil;
    [self.snapshotView removeFromSuperview];
    self.snapshotView = nil;
    self.sourceImage = nil;
    self.sourceCIImage = nil;
    self.clampFilter = nil;
    self.blurFilter = nil;
}

- (void)dealloc {
    [self.displayLink invalidate];
}
@end

@interface NCLRRootController : UIViewController
@property (nonatomic, strong) UIView *sidebar;
@property (nonatomic, strong) NCLRSidebarController *sidebarController;
@property (nonatomic, strong) UIView *content;
@property (nonatomic, assign) NSInteger page;
@property (nonatomic, assign) NSInteger initialPage;
@property (nonatomic, strong) NCLRPageTransitionCoordinator *pageTransitionCoordinator;
@property (nonatomic, strong) UIViewController *currentPageController;
@property (nonatomic, strong) UIViewController *outgoingPageController;
@property (nonatomic, assign) NSUInteger transitionGeneration;
@property (nonatomic, assign) BOOL hasDisplayedPage;
@property (nonatomic, assign) BOOL transitionInFlight;
@end

@implementation NCLRRootController
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = NCLRCanvas();

    self.sidebar = [[UIView alloc] init];
    self.sidebar.translatesAutoresizingMaskIntoConstraints = NO;
    self.sidebar.backgroundColor = NCLRCanvas();
    self.sidebar.clipsToBounds = YES;
    [self.view addSubview:self.sidebar];

    self.content = [[UIView alloc] init];
    self.content.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:self.content];
    [NSLayoutConstraint activateConstraints:@[
        [self.sidebar.leadingAnchor constraintEqualToAnchor:self.view.leadingAnchor],
        [self.sidebar.topAnchor constraintEqualToAnchor:self.view.topAnchor],
        [self.sidebar.bottomAnchor constraintEqualToAnchor:self.view.bottomAnchor],
        [self.sidebar.widthAnchor constraintEqualToConstant:228.0],
        [self.content.leadingAnchor constraintEqualToAnchor:self.sidebar.trailingAnchor],
        [self.content.trailingAnchor constraintEqualToAnchor:self.view.trailingAnchor],
        [self.content.topAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.topAnchor],
        [self.content.bottomAnchor constraintEqualToAnchor:self.view.bottomAnchor],
    ]];

    __weak typeof(self) weakSelf = self;
    self.sidebarController = [[NCLRSidebarController alloc]
        initWithCanvasColor:NCLRCanvas()
        selectionColor:NCLRSidebarSelectionColor()
        selectedForegroundColor:NCLRSidebarSelectedForeground()
        foregroundColor:NCLRSidebarUnselectedForeground()
        accentColor:NCLRAccent()
        selectionHandler:^(NSInteger page) {
            [weakSelf showPage:page];
        }];
    [self addChildViewController:self.sidebarController];
    UIView *sidebarView = self.sidebarController.view;
    sidebarView.translatesAutoresizingMaskIntoConstraints = NO;
    [self.sidebar addSubview:sidebarView];
    [NSLayoutConstraint activateConstraints:@[
        [sidebarView.leadingAnchor constraintEqualToAnchor:self.sidebar.leadingAnchor],
        [sidebarView.trailingAnchor constraintEqualToAnchor:self.sidebar.trailingAnchor],
        [sidebarView.topAnchor constraintEqualToAnchor:self.sidebar.topAnchor],
        [sidebarView.bottomAnchor constraintEqualToAnchor:self.sidebar.bottomAnchor],
    ]];
    [self.sidebarController didMoveToParentViewController:self];

    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(refreshAccount)
                                                 name:NCLRAvatarUpdatedNotification
                                               object:nil];
    self.pageTransitionCoordinator = [[NCLRPageTransitionCoordinator alloc]
        initWithContainerView:self.content];
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(cancelPageTransitionNotification:)
                                                 name:UIApplicationDidEnterBackgroundNotification
                                               object:nil];
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(cancelPageTransitionNotification:)
                                                 name:UIAccessibilityReduceMotionStatusDidChangeNotification
                                               object:nil];
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(pageBlurPreferenceChanged:)
                                                 name:NCLRPageTransitionBlurPreferenceChangedNotification
                                               object:nil];
    [self showPage:self.initialPage];
}

- (void)dealloc {
    [[NSNotificationCenter defaultCenter] removeObserver:self];
    [self.pageTransitionCoordinator cancel];
}

- (void)viewSafeAreaInsetsDidChange {
    [super viewSafeAreaInsetsDidChange];
    if (self.transitionInFlight) {
        [self cancelPageTransition];
    }
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    [self.pageTransitionCoordinator updateSnapshotFrame];
}

- (void)viewWillTransitionToSize:(CGSize)size
       withTransitionCoordinator:(id<UIViewControllerTransitionCoordinator>)coordinator {
    [self cancelPageTransition];
    [super viewWillTransitionToSize:size withTransitionCoordinator:coordinator];
}

- (void)viewWillDisappear:(BOOL)animated {
    [self cancelPageTransition];
    [super viewWillDisappear:animated];
}

- (void)traitCollectionDidChange:(UITraitCollection *)previousTraitCollection {
    [super traitCollectionDidChange:previousTraitCollection];
    if (previousTraitCollection != nil &&
        self.traitCollection.userInterfaceStyle != previousTraitCollection.userInterfaceStyle) {
        [self cancelPageTransition];
        if (NCLRThemeModeValue == NCLRThemeModeSystem && self.view.window.rootViewController == self) {
            NCLRThemeResolveFromTraitCollection(self.traitCollection);
            NSInteger page = self.page;
            NCLRRootController *root = [[NCLRRootController alloc] init];
            root.initialPage = page;
            self.view.window.rootViewController = root;
        }
    }
}

- (void)showPage:(NSInteger)page {
    if (self.hasDisplayedPage && page == self.page) {
        return;
    }
    [self transitionToPage:page forceReload:NO];
}

- (void)reloadCurrentPage {
    [self transitionToPage:self.page forceReload:YES];
}

- (void)updateNavigationSelectionForPage:(NSInteger)page animated:(BOOL)animated {
    [self.sidebarController setSelectedPage:page animated:animated];
}

- (void)detachController:(UIViewController *)controller {
    if (controller == nil || controller.parentViewController != self) {
        return;
    }
    [controller willMoveToParentViewController:nil];
    [controller.view removeFromSuperview];
    [controller removeFromParentViewController];
}

- (void)cancelPageTransition {
    self.transitionGeneration += 1;
    self.transitionInFlight = NO;
    [self.pageTransitionCoordinator cancel];
    [self.currentPageController.view.layer removeAllAnimations];
    self.currentPageController.view.alpha = 1.0;
    self.currentPageController.view.transform = CGAffineTransformIdentity;
    [self detachController:self.outgoingPageController];
    self.outgoingPageController = nil;
}

- (void)cancelPageTransitionNotification:(NSNotification *)notification {
    [self cancelPageTransition];
}

- (void)pageBlurPreferenceChanged:(NSNotification *)notification {
    if (self.transitionInFlight) {
        [self cancelPageTransition];
    }
}

- (UIViewController *)controllerForPage:(NSInteger)page {
    UIViewController *controller = nil;
    switch (page) {
        case 1: controller = [[NCLRVersionsController alloc] init]; break;
        case 2: controller = [[NCLRModsController alloc] init]; break;
        case 3: {
            NCLRPackController *c = [[NCLRPackController alloc] init];
            c.pageTitle = @"光影包";
            c.pageSubtitle = @"导入和管理本地光影包";
            c.directoryName = @"shaderpacks";
            c.emptyText = @"还没有光影包。点击右上角导入 .zip / .hshader，或直接放入 shaderpacks 文件夹。";
            c.extensions = @[@"zip", @"hshader"];
            c.noteText = @"目录：Documents/shaderpacks。经典 shaders/ 文件夹、.zip 或 .hshader 都可被 Horizon 读取。";
            controller = c;
            break;
        }
        case 4: {
            NCLRPackController *c = [[NCLRPackController alloc] init];
            c.pageTitle = @"资源包";
            c.pageSubtitle = @"导入和管理本地资源包";
            c.directoryName = @"resourcepacks";
            c.emptyText = @"还没有资源包。点击右上角导入 .zip，或直接放入 resourcepacks 文件夹。";
            c.extensions = @[@"zip"];
            c.noteText = @"目录：Documents/resourcepacks。导入后在游戏内资源包页面启用。";
            controller = c;
            break;
        }
        case 5: controller = [[NCLRTouchPageController alloc] init]; break;
        case 6: controller = [[NCLRSettingsController alloc] init]; break;
        case 7: controller = [[NCLRAccountController alloc] init]; break;
        default: controller = [[NCLRHomeController alloc] init]; break;
    }
    return controller;
}

- (void)transitionToPage:(NSInteger)page forceReload:(BOOL)forceReload {
    NSInteger previousPage = self.page;
    BOOL firstPage = !self.hasDisplayedPage;
    BOOL reducedMotion = UIAccessibilityIsReduceMotionEnabled();
    BOOL animated = !firstPage && !forceReload;
    NSInteger direction = page >= previousPage ? 1 : -1;

    self.page = page;
    [self updateNavigationSelectionForPage:page animated:animated];
    [self cancelPageTransition];

    UIViewController *oldController = self.currentPageController;
    BOOL useBlur = animated && !reducedMotion && NCLRPageTransitionBlurEnabled();
    UIImage *snapshot = useBlur
        ? [self.pageTransitionCoordinator captureSnapshotFromView:self.view]
        : nil;
    if (snapshot == nil || ![self.pageTransitionCoordinator installSnapshot:snapshot]) {
        useBlur = NO;
        [self.pageTransitionCoordinator cancel];
    }

    if (oldController != nil && (firstPage || forceReload || useBlur)) {
        [self detachController:oldController];
    }

    UIViewController *controller = [self controllerForPage:page];
    if ([controller isKindOfClass:[NCLRPageController class]]) {
        __weak typeof(self) weakSelf = self;
        ((NCLRPageController *)controller).onDataChanged = ^{
            [weakSelf reloadCurrentPage];
        };
    }
    [self addChildViewController:controller];
    controller.view.translatesAutoresizingMaskIntoConstraints = NO;
    [self.content addSubview:controller.view];
    [NSLayoutConstraint activateConstraints:@[
        [controller.view.leadingAnchor constraintEqualToAnchor:self.content.leadingAnchor],
        [controller.view.trailingAnchor constraintEqualToAnchor:self.content.trailingAnchor],
        [controller.view.topAnchor constraintEqualToAnchor:self.content.topAnchor],
        [controller.view.bottomAnchor constraintEqualToAnchor:self.content.bottomAnchor],
    ]];
    [controller didMoveToParentViewController:self];

    self.outgoingPageController = oldController;
    self.currentPageController = controller;
    self.hasDisplayedPage = YES;
    if (!animated) {
        controller.view.alpha = 1.0;
        controller.view.transform = CGAffineTransformIdentity;
        [self detachController:self.outgoingPageController];
        self.outgoingPageController = nil;
        [self refreshAccount];
        return;
    }

    CGFloat enterOffset = reducedMotion ? 12.0 : 46.0;
    CGFloat enterDuration = reducedMotion ? 0.192 : 0.336;
    controller.view.alpha = 0.0;
    controller.view.transform = CGAffineTransformMakeTranslation(0.0,
                                                                  enterOffset * direction);

    NSUInteger generation = self.transitionGeneration;
    if (useBlur) {
        self.pageTransitionCoordinator.direction = direction;
        [self.pageTransitionCoordinator startBlur];
    } else if (oldController != nil) {
        CGFloat exitOffset = reducedMotion ? 8.0 : 16.0;
        oldController.view.alpha = 1.0;
        oldController.view.transform = CGAffineTransformIdentity;
        [UIView animateWithDuration:(reducedMotion ? 0.064 : 0.096)
                              delay:0.0
                            options:UIViewAnimationOptionBeginFromCurrentState |
                                    UIViewAnimationOptionAllowUserInteraction |
                                    UIViewAnimationOptionCurveEaseIn
                         animations:^{
            oldController.view.alpha = 0.0;
            oldController.view.transform = CGAffineTransformMakeTranslation(0.0,
                                                                              -exitOffset * direction);
        } completion:^(BOOL finished) {
            if (self.transitionGeneration == generation &&
                self.outgoingPageController == oldController) {
                [self detachController:oldController];
                self.outgoingPageController = nil;
            }
        }];
    }

    self.transitionInFlight = YES;
    [UIView animateWithDuration:enterDuration
                          delay:useBlur || reducedMotion ? 0.0 : 0.072
         usingSpringWithDamping:reducedMotion ? 1.0 : 0.82
          initialSpringVelocity:reducedMotion ? 0.0 : 0.5
                        options:UIViewAnimationOptionBeginFromCurrentState |
                                UIViewAnimationOptionAllowUserInteraction |
                                UIViewAnimationOptionCurveEaseInOut
                    animations:^{
        controller.view.alpha = 1.0;
        controller.view.transform = CGAffineTransformIdentity;
    } completion:^(BOOL finished) {
        if (self.transitionGeneration == generation &&
            self.currentPageController == controller) {
            controller.view.alpha = 1.0;
            controller.view.transform = CGAffineTransformIdentity;
            self.transitionInFlight = NO;
            [self detachController:self.outgoingPageController];
            self.outgoingPageController = nil;
        }
    }];
}

- (void)refreshAccount {
    NCLRAuth *auth = NCLRAuth.shared;
    BOOL premium = auth.token.length > 0;
    NSString *name = premium ? (auth.name.length ? auth.name : @"正版用户") : @"未登录";
    [self.sidebarController updateAccountWithName:name
                                          detail:@"Microsoft 账号"
                                       avatarURL:auth.avatarURL];
}
@end

#pragma mark - App

// iOS shows its local-network prompt the first time an app touches the LAN.
// A short Bonjour browse at startup asks it once, before the player tries to
// join a LAN world (iOS has no cellular permission prompt; cellular data is
// used automatically when there is no Wi-Fi).
@interface NCLRLocalNetworkPermission : NSObject <NSNetServiceBrowserDelegate>
@property (nonatomic, strong) NSNetServiceBrowser *browser;
+ (instancetype)shared;
- (void)askOnFirstLaunch;
@end

@implementation NCLRLocalNetworkPermission
+ (instancetype)shared {
    static NCLRLocalNetworkPermission *permission;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ permission = [[NCLRLocalNetworkPermission alloc] init]; });
    return permission;
}

- (void)askOnFirstLaunch {
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    if ([defaults boolForKey:@"NCLRLocalNetworkAsked"]) return;
    [defaults setBool:YES forKey:@"NCLRLocalNetworkAsked"];
    self.browser = [NSNetServiceBrowser new];
    self.browser.delegate = self;
    [self.browser searchForServicesOfType:@"_minecraft._tcp" inDomain:@"local."];
    __weak typeof(self) weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(8.0 * NSEC_PER_SEC)),
                   dispatch_get_main_queue(), ^{
        [weakSelf.browser stop];
        weakSelf.browser = nil;
    });
}
@end

@interface NCLRSceneDelegate : UIResponder <UIWindowSceneDelegate>
@property (nonatomic, strong) UIWindow *window;
@end

// The first launch asks for local-network access with a Bonjour browse. A
// short request to the project host there also makes the app open a real
// network path immediately, so the wireless-data prompt lands on the launcher
// instead of in the middle of the first resource download.
static void NCLRWarmUpNetwork(void) {
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    if ([defaults boolForKey:@"NCLRNetworkWarmupDone"]) return;
    [defaults setBool:YES forKey:@"NCLRNetworkWarmupDone"];
    NSURLSessionConfiguration *config = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    config.timeoutIntervalForRequest = 3.0;
    config.timeoutIntervalForResource = 3.0;
    NSURLSession *session = [NSURLSession sessionWithConfiguration:config];
    NSURLRequest *request = [NSURLRequest requestWithURL:[NSURL URLWithString:@"https://nclauncher.top/"]
                                             cachePolicy:NSURLRequestReloadIgnoringLocalCacheData
                                         timeoutInterval:3.0];
    [[session dataTaskWithRequest:request
               completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
        (void)data; (void)response; (void)error;
        [session finishTasksAndInvalidate];
    }] resume];
}

@implementation NCLRSceneDelegate
- (void)scene:(UIScene *)scene
    willConnectToSession:(UISceneSession *)session
                 options:(UISceneConnectionOptions *)connectionOptions {
    if (![scene isKindOfClass:[UIWindowScene class]]) {
        return;
    }
    NCLRLog(@"scene connected");
    UIWindowScene *windowScene = (UIWindowScene *)scene;
    NCLRThemeLoad();
    self.window = [[UIWindow alloc] initWithWindowScene:windowScene];
    self.window.overrideUserInterfaceStyle = NCLRThemeOverrideStyle();
    NCLRThemeResolveFromTraitCollection(self.window.traitCollection);
    self.window.rootViewController = [[NCLRRootController alloc] init];
    self.window.windowLevel = UIWindowLevelNormal;
    [self.window makeKeyAndVisible];
    dispatch_async(dispatch_get_main_queue(), ^{
        NCLRWarmUpNetwork();
        [[NCLRLocalNetworkPermission shared] askOnFirstLaunch];
    });
}

// Returning from the background leaves the session deactivated on some
// devices; the game's output is silent until it is activated again. Activating
// the mixable category here does not take the output from another player.
- (void)sceneDidBecomeActive:(UIScene *)scene {
    if (!NCLRGameAudioActive) return;
    NCLRConfigureAudioSessionForMixing();
}
@end

@interface NCLRAppDelegate : UIResponder <UIApplicationDelegate>
@end

static UIWindow *NCLRIMEKeyWindow(void) {
    UIWindow *fallback = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (window.hidden || window.alpha < 0.01) continue;
            if (window.isKeyWindow) return window;
            if (!fallback) fallback = window;
        }
    }
    return fallback;
}

// The shell owns the text-input responder while the game wants the keyboard.
// Winit's view only implements UIKeyInput, which cannot compose Chinese; a real
// UITextView can, and its committed text goes to the game as WindowEvent::Ime.
@interface NCLRTextInput : NSObject <UITextViewDelegate>
@property (nonatomic, strong) UITextView *textView;
@property (nonatomic, copy) NSString *lastText;
+ (instancetype)shared;
- (void)begin;
- (void)end;
@end

@implementation NCLRTextInput
+ (instancetype)shared {
    static NCLRTextInput *input;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ input = [[NCLRTextInput alloc] init]; });
    return input;
}

- (void)begin {
    UIWindow *window = NCLRIMEKeyWindow();
    if (!window) return;
    if (!self.textView) {
        UITextView *view = [[UITextView alloc] initWithFrame:
            CGRectMake(0.0, window.bounds.size.height - 1.0, 1.0, 1.0)];
        view.backgroundColor = UIColor.clearColor;
        view.tintColor = UIColor.clearColor;
        view.alpha = 0.02;
        view.keyboardType = UIKeyboardTypeDefault;
        view.autocorrectionType = UITextAutocorrectionTypeNo;
        view.autocapitalizationType = UITextAutocapitalizationTypeNone;
        view.spellCheckingType = UITextSpellCheckingTypeNo;
        view.delegate = self;
        self.textView = view;
    }
    // Keep whatever was typed before the keyboard was collapsed: the game's
    // chat field still holds it, and clearing here made the text view start
    // from an empty line, so editing (backspace, selection) no longer matched
    // the text the player saw.
    [window addSubview:self.textView];
    [self.textView becomeFirstResponder];
}

- (void)end {
    [self.textView resignFirstResponder];
    [self.textView removeFromSuperview];
}

- (void)textViewDidChange:(UITextView *)textView {
    // While a Chinese keyboard composes, the text view holds marked (pinyin)
    // text; only the committed string is text the game should receive.
    if (textView.markedTextRange != nil) return;
    [self flushText:textView.text ?: @""];
}

- (void)flushText:(NSString *)text {
    NSString *previous = self.lastText ?: @"";
    if ([text isEqualToString:previous]) return;
    self.lastText = text;
    if (text.length > previous.length && [text hasPrefix:previous]) {
        [self commit:[text substringFromIndex:previous.length]];
        return;
    }
    if (text.length < previous.length && [previous hasPrefix:text]) {
        for (NSUInteger index = 0; index < previous.length - text.length; index++) {
            [self backspace];
        }
        return;
    }
    NSUInteger prefix = 0;
    NSUInteger limit = MIN(text.length, previous.length);
    while (prefix < limit && [text characterAtIndex:prefix] == [previous characterAtIndex:prefix]) {
        prefix++;
    }
    NSString *tail = [text substringFromIndex:prefix];
    if (tail.length > 0) {
        [self commit:tail];
    } else {
        [self backspace];
    }
}

- (BOOL)textView:(UITextView *)textView
    shouldChangeTextInRange:(NSRange)range
            replacementText:(NSString *)text {
    if ([text isEqualToString:@"\n"]) {
        horizon_ios_hardware_key(0x28, 1, 0, 0);
        horizon_ios_hardware_key(0x28, 0, 0, 0);
        // Enter submits the message and closes the chat: the next open starts
        // a new line. A collapsed keyboard keeps its draft.
        self.textView.text = @"";
        self.lastText = @"";
        return NO;
    }
    return YES;
}

- (void)commit:(NSString *)text {
    if (text.length == 0) return;
    horizon_ios_text_commit(text.UTF8String);
}

- (void)backspace {
    horizon_ios_hardware_key(0x2A, 1, 0, 0);
    horizon_ios_hardware_key(0x2A, 0, 0, 0);
}
@end

static void NCLRTextInputBeginHook(void) {
    dispatch_async(dispatch_get_main_queue(), ^{ [[NCLRTextInput shared] begin]; });
}

static void NCLRTextInputEndHook(void) {
    dispatch_async(dispatch_get_main_queue(), ^{ [[NCLRTextInput shared] end]; });
}

@implementation NCLRAppDelegate
- (BOOL)application:(UIApplication *)application
    didFinishLaunchingWithOptions:(NSDictionary *)launchOptions {
    // Reconnect the background download session a previous launch left, so its
    // delegate hears about the files it finished while the app was away.
    (void)[NCLRBackgroundDownloads shared];
    NCLRInstallCrashHandlers();
    NCLRLog(@"launch iOS %@ model %@", UIDevice.currentDevice.systemVersion,
            UIDevice.currentDevice.model);
    horizon_ios_set_text_input_hooks(NCLRTextInputBeginHook, NCLRTextInputEndHook);
    // A call or Siri interrupts the mixable session; when the system says the
    // game may resume, re-arm the same category so the engine gets its output
    // back without taking Apple Music or a picture-in-picture player down.
    [NSNotificationCenter.defaultCenter addObserver:self
                                           selector:@selector(audioSessionInterrupted:)
                                               name:AVAudioSessionInterruptionNotification
                                             object:nil];
    [NSNotificationCenter.defaultCenter addObserver:self
                                           selector:@selector(audioRouteChanged:)
                                               name:AVAudioSessionRouteChangeNotification
                                             object:nil];
    if ([NCLRActiveTouchController() isEqualToString:@"touchpad"] &&
        ![NSFileManager.defaultManager fileExistsAtPath:NCLRTouchpadPath()]) {
        NSError *error = nil;
        if (![NCLRReadTouchpadProfile() prepareForGameWithError:&error]) {
            NSLog(@"Unable to create the default touchpad layout: %@", error);
        }
    }
    (void)NCLRInputPreferences.shared;
    return YES;
}

- (void)applicationDidEnterBackground:(UIApplication *)application {
    [[NCLRTextInput shared] end];
}

- (void)application:(UIApplication *)application
    handleEventsForBackgroundURLSession:(NSString *)identifier
    completionHandler:(void (^)(void))completionHandler {
    if ([identifier isEqualToString:NCLRBackgroundSessionIdentifier]) {
        [[NCLRBackgroundDownloads shared] handleEventsForBackgroundURLSession:completionHandler];
    } else {
        completionHandler();
    }
}

- (void)audioRouteChanged:(NSNotification *)note {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!NCLRGameAudioActive || !NCLRVoiceAudioActive) return;
        AVAudioSession *audio = AVAudioSession.sharedInstance;
        for (AVAudioSessionPortDescription *port in audio.currentRoute.outputs) {
            if ([port.portType isEqualToString:AVAudioSessionPortBuiltInSpeaker]) return;
        }
        NSError *error = nil;
        if (![audio overrideOutputAudioPort:AVAudioSessionPortOverrideSpeaker error:&error]) {
            NCLRLog(@"audio: restoring speaker failed: %@", error.localizedDescription);
        }
    });
}

- (void)audioSessionInterrupted:(NSNotification *)note {
    if (!NCLRGameAudioActive) return;
    NSNumber *type = note.userInfo[AVAudioSessionInterruptionTypeKey];
    if (type.unsignedIntegerValue != AVAudioSessionInterruptionTypeEnded) return;
    NSNumber *options = note.userInfo[AVAudioSessionInterruptionOptionKey];
    if (!(options.unsignedIntegerValue & AVAudioSessionInterruptionOptionShouldResume)) return;
    if (NCLRVoiceAudioActive) NCLRConfigureAudioSessionForVoice();
    else NCLRConfigureAudioSessionForMixing();
}
@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        // The launcher owns UIApplicationMain. The engine is started later,
        // from launchTapped, through patched winit's late-start path.
        return UIApplicationMain(argc, argv, nil, NSStringFromClass([NCLRAppDelegate class]));
    }
}
