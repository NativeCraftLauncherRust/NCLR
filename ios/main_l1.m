#import <UIKit/UIKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <ImageIO/ImageIO.h>
#import "NCLRSidebar.h"
#import "NCLRSkyIsland.h"
#import "NCLRLauncherPageContent.h"
#import "NCLRInstancePack.h"
#import "NCLRAccountSheets.h"
#import "NCLRAuthSession.h"
#import "NCLRTouchpad.h"
#import "NCLRKeyMouseSynthHost.h"
#import "NCLRResourceDownloader.h"
#import "NCLRDownloadCenter.h"
#import "NCLRModCommunity.h"
#import "NCLRMultiplayerRooms.h"
#import <AVFoundation/AVFoundation.h>
#include "NCLRVoice.inc"
#import <CoreHaptics/CoreHaptics.h>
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
#include <fcntl.h>
#include <unistd.h>
#include <string.h>
#include <math.h>
#include <stdint.h>
#include <limits.h>
#include <execinfo.h>
#include <signal.h>
#include <stdatomic.h>
#include <pthread.h>
#include <errno.h>
#import <mach/mach.h>
#include <os/proc.h>

// Older cached engines can still launch without the Direct Multiplayer UI.
extern void nclr_direct_install(void (*callback)(uint32_t, bool)) __attribute__((weak_import));
extern void nclr_direct_background(void) __attribute__((weak_import));

static void NCLRInviteAction(uint32_t number, bool share) {
    dispatch_async(dispatch_get_main_queue(), ^{
        NSString *code = [NSString stringWithFormat:@"%06u", (unsigned)number];
        if (!share) {
            UIPasteboard.generalPasteboard.string = code;
            return;
        }
        for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
            if (![scene isKindOfClass:UIWindowScene.class] ||
                scene.activationState != UISceneActivationStateForegroundActive) continue;
            for (UIWindow *window in ((UIWindowScene *)scene).windows) {
                if (!window.isKeyWindow || !window.rootViewController) continue;
                UIViewController *vc = window.rootViewController;
                while (vc.presentedViewController) vc = vc.presentedViewController;
                UIActivityViewController *sheet = [[UIActivityViewController alloc]
                    initWithActivityItems:@[code] applicationActivities:nil];
                sheet.popoverPresentationController.sourceView = vc.view;
                sheet.popoverPresentationController.sourceRect = CGRectMake(
                    CGRectGetMidX(vc.view.bounds), CGRectGetMidY(vc.view.bounds), 1, 1);
                [vc presentViewController:sheet animated:YES completion:nil];
                return;
            }
        }
    });
}

extern char *horizon_ios_java_mod_directory(void);
extern void horizon_ios_set_java_native_profile(const char *profile);
extern char *horizon_ios_validate_fabric_report(const char *home, const char *profile,
                                              const char *path, const char *resources);
extern char *horizon_ios_convert_fabric_item(const char *input, const char *output, uint8_t *duck);
extern char *horizon_ios_convert_fabric_item_with_client(const char *input, const char *output,
                                                        const char *client_jar, uint8_t *duck);
extern uint8_t horizon_ios_fabric_codec_upgrade(const char *installed, const char *converted);
extern void nclr_community_free(char *result);
extern int horizon_ios_run(const char *resources, const char *game_dir);
extern void horizon_ios_add_motion(double dx, double dy);
extern void horizon_ios_set_hardware_input(int attached, int mouse, int ownPointer);
extern void horizon_ios_set_keyboard_connected(int connected);
extern void horizon_ios_set_indirect_pointer_as_mouse(int enabled);
extern int horizon_ios_pointer_hidden(void);
extern int horizon_ios_menu_open(void);
extern void horizon_ios_hardware_key(uint16_t usage, int pressed, int repeat, uint8_t modifiers);
extern void horizon_ios_hardware_mouse_motion(double dx, double dy, double x, double y);
extern void horizon_ios_hardware_mouse_delta(double dx, double dy);
extern void horizon_ios_hardware_mouse_position(double x, double y);
extern void horizon_ios_set_locked_mouse_cursor(int locked);
extern void horizon_ios_hardware_mouse_button(int button, int pressed);
extern void horizon_ios_hardware_mouse_scroll(double dx, double dy);
extern void horizon_ios_poll_hardware_mouse(void);
extern void horizon_ios_set_mouse_look_sensitivity(double sensitivity);
extern void horizon_ios_release_hardware_keys(void);
extern void horizon_ios_gamepad_state(uint32_t buttons, float left_x, float left_y,
                                      float right_x, float right_y, float left_trigger,
                                      float right_trigger);
extern void horizon_ios_set_touches_idle(int idle);
extern void horizon_ios_set_game_foreground(int active);
extern void horizon_ios_gamepad_device(int family);
extern unsigned long long horizon_ios_take_rumble(void);
extern void horizon_ios_set_touch_option(int option, double value);
extern void horizon_ios_set_virtual_mouse_speed(double speed);
extern uint32_t horizon_ios_take_touch_haptic(void);
extern void horizon_ios_audio_output_changed(void);
extern void horizon_ios_text_commit(const char *text);
extern void horizon_ios_set_keyboard_layout(double top, double bottom, double safeTop, double safeBottom,
                                            double safeLeft, double safeRight);
extern void horizon_ios_set_menu_presenter(bool (*presenter)(uint64_t surface));
extern void horizon_ios_set_text_input_hooks(void (*begin)(void), void (*end)(void));
extern void horizon_ios_set_file_picker_hook(void (*hook)(uint64_t request, const char *destination, const char *extensions));
extern void horizon_ios_file_picker_done(uint64_t request, int32_t copied);
extern void horizon_ios_touch(uint64_t touch_id, int phase, double x, double y);
extern void horizon_ios_set_virtual_mouse(int active);
extern void horizon_ios_set_virtual_mouse_mode(int enabled);

static BOOL NCLRPointerLockWanted = NO;
static BOOL NCLRHardwareGameActive = NO;
static NSUInteger NCLRLegacyUIKitDispatchDepth = 0;

@protocol NCLRGamePointerLock
- (void)nclrSetPointerLockWanted:(BOOL)wanted;
@end

@interface NCLRTouchOverlayController : UIViewController
@end

@implementation NCLRTouchOverlayController
- (BOOL)prefersPointerLocked {
    return NCLRPointerLockWanted;
}
- (BOOL)prefersHomeIndicatorAutoHidden {
    return YES;
}
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures {
    return UIRectEdgeBottom;
}
@end

@class NCLRResourcePreparer;
static NSString *const NCLRPrepareProgressNotification = @"NCLRPrepareProgress";
static NSString *const NCLRPrepareFinishedNotification = @"NCLRPrepareFinished";
static NSString *const NCLRAvatarUpdatedNotification = @"NCLRAvatarUpdated";
static NSString *const NCLRAuthSessionChangedNotification = @"NCLRAuthSessionChanged";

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

@interface NCLRResourcePreparer : NSObject
+ (instancetype)shared;
- (void)prepareWithProgress:(void (^)(NSString *line))progress
                 completion:(void (^)(NSString *error))completion;
@property (nonatomic, copy) NSString *lastLine;
@property (nonatomic, assign) float progressValue;
@property (nonatomic, assign) BOOL preparing;
@property (atomic, assign) BOOL cancelRequested;
@property (nonatomic, assign) BOOL cancellable;
@property (atomic, strong) NCLRResourceDownloader *downloader;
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
extern void horizon_ios_free_string(char *value);
extern char *horizon_ios_game_menu(const char *operation, const char *source, const char *destination);

@interface NCLRMenuRuntime : NSObject
+ (void)configure:(NSData *)data root:(NSString *)root player:(NSString *)player
          version:(NSString *)version skin:(NSString *)skin fabric:(BOOL)fabric;
+ (void)tick:(UIWindowScene *)scene;
+ (BOOL)prepareSurface:(uint64_t)surface inScene:(UIWindowScene *)scene;
+ (BOOL)visible;
+ (void)stop;
@end
@interface NCLRMenuWindow : UIWindow
@end

static NSDictionary *NCLRReadGameMenu(NSString *path) {
    if (!path.length) return nil;
    char *result = horizon_ios_game_menu("inspect", path.fileSystemRepresentation, "");
    if (!result) return nil;
    NSData *data = [NSData dataWithBytes:result length:strlen(result)];
    horizon_ios_free_string(result);
    return [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
}


static NSString *const kNCLRService = @"dev.zrxmaxlnx.nclr.launcher";
static NSString *const kNCLRAccount = @"minecraft-access-token";
static NSString *const kNCLRClientKey = @"NCLRMicrosoftClientID";
static NSString *const kNCLRDefaultClientID = @"da723f82-1e03-48ef-b3ae-313b2e4c34ca";
static NSString *const kNCLRAccountNameKey = @"NCLRAccountName";
static NSString *const kNCLRAccountUUIDKey = @"NCLRAccountUUID";
static const NSInteger NCLRDownloadPage = 5;
static const NSInteger NCLRMultiplayerPage = 6;
static const NSInteger NCLRTouchPage = 7;
static const NSInteger NCLRSettingsPage = 8;
static const NSInteger NCLRAccountPage = 9;

static BOOL NCLRIsValidPlayerName(NSString *name) {
    NSCharacterSet *invalid = [[NSCharacterSet characterSetWithCharactersInString:
        @"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_"] invertedSet];
    return name.length > 0 && name.length <= 16 && [name rangeOfCharacterFromSet:invalid].location == NSNotFound;
}

static NSString *NCLRString(id value);
static NSString *NCLRDocuments(void);

// The selected instance home is shared by the UIKit editors and the Rust
// launch bridge. It is assigned after the instance catalog loads.
static NSString *NCLRActiveInstanceHome = nil;
static NSString *NCLRActiveInstanceConfigHome = nil;

static NSString *NCLRInstanceHome(void) {
    return NCLRActiveInstanceHome.length ? NCLRActiveInstanceHome : NCLRDocuments();
}

static NSString *NCLRInstanceConfigHome(void) {
    return NCLRActiveInstanceConfigHome.length ? NCLRActiveInstanceConfigHome : NCLRInstanceHome();
}

#pragma mark - Community room launch context

// Swift owns the community HTTP flow. This small main-thread context keeps the
// chosen room across the trip back to the Home page and only materialises the
// engine JSON immediately before a game launch.
static NSDictionary *NCLRRoomPendingContext;

static BOOL NCLRRoomText(NSString *value, NSUInteger maximum) {
    if (![value isKindOfClass:NSString.class] || value.length == 0 ||
        [value lengthOfBytesUsingEncoding:NSUTF8StringEncoding] > maximum) return NO;
    return [value rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet].location == NSNotFound;
}

static BOOL NCLRRoomDigits(NSString *value, NSUInteger length) {
    if (![value isKindOfClass:NSString.class] || value.length != length) return NO;
    NSCharacterSet *digits = [NSCharacterSet characterSetWithCharactersInString:@"0123456789"];
    return [value rangeOfCharacterFromSet:digits.invertedSet].location == NSNotFound;
}

static BOOL NCLRRoomWorldName(NSString *value) {
    return NCLRRoomText(value, 255) && ![value isEqual:@"."] && ![value isEqual:@".."] &&
        [value rangeOfString:@".."].location == NSNotFound &&
        [value rangeOfString:@"/"].location == NSNotFound &&
        [value rangeOfString:@"\\"].location == NSNotFound;
}

static NSString *NCLRRoomStatePath(void) {
    return [NSTemporaryDirectory() stringByAppendingPathComponent:@"nclr-room-session.json"];
}

void NCLRRoomLaunchCleanup(void) {
    unsetenv("HORIZON_ROOM_STATE_FILE");
    [NSFileManager.defaultManager removeItemAtPath:NCLRRoomStatePath() error:nil];
}

void NCLRRoomSessionReset(void) {
    NCLRRoomLaunchCleanup();
    NCLRRoomPendingContext = nil;
}

BOOL NCLRRoomSessionIsActive(void) {
    return NCLRRoomPendingContext != nil;
}

NSDictionary<NSString *, id> *NCLRRoomActiveContext(void) {
    NSDictionary *pending = NCLRRoomPendingContext;
    NSDictionary *session = pending[@"session"];
    if (![session isKindOfClass:NSDictionary.class]) return nil;
    NSMutableDictionary *visible = [@{
        @"role": session[@"role"] ?: @"",
        @"roomID": session[@"room_id"] ?: @"",
        @"accountOwner": pending[@"accountOwner"] ?: @"",
        @"seat": pending[@"seat"] ?: @"",
        @"instanceID": pending[@"instanceID"] ?: @"",
        @"instanceHome": pending[@"instanceHome"] ?: @"",
        @"gameVersion": pending[@"gameVersion"] ?: @"",
    } mutableCopy];
    for (NSString *key in @[@"world", @"host_name", @"code"]) {
        if ([session[key] isKindOfClass:NSString.class]) visible[key] = session[key];
    }
    return visible;
}

BOOL NCLRRoomActivateHost(NSString *roomID, NSString *roomToken, NSString *seat, NSString *world,
                          NSString *instanceID, NSString *instanceHome, NSString *gameVersion,
                          NSString *accountOwner, BOOL allowOffline) {
    if (![NSThread isMainThread] || !NCLRRoomDigits(roomID, 8) || seat.length != 32 ||
        ![roomToken isKindOfClass:NSString.class] || roomToken.length != 43 ||
        [roomToken rangeOfCharacterFromSet:
            [[NSCharacterSet characterSetWithCharactersInString:
                @"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-"] invertedSet]].location != NSNotFound ||
        !NCLRRoomWorldName(world) || !NCLRRoomText(instanceID, 160) ||
        ![instanceHome isKindOfClass:NSString.class] || !instanceHome.isAbsolutePath ||
        (gameVersion.length && !NCLRRoomText(gameVersion, 64)) ||
        !NCLRRoomText(accountOwner, 64)) return NO;
    NSMutableDictionary *session = [@{
        @"room_id": roomID, @"role": @"host", @"room_token": roomToken,
        @"world": world, @"instance_id": instanceID, @"allow_offline": @(allowOffline),
        @"required_mods": @[],
    } mutableCopy];
    if (gameVersion.length) session[@"game_version"] = gameVersion;
    NCLRRoomPendingContext = @{@"session": session, @"instanceID": instanceID,
        @"instanceHome": instanceHome, @"gameVersion": gameVersion ?: @"",
        @"accountOwner": accountOwner, @"seat": seat};
    return YES;
}

BOOL NCLRRoomActivateGuest(NSString *roomID, NSString *seat, NSString *code, NSString *ticket, NSString *hostName,
                           NSString *instanceID, NSString *instanceHome, NSString *gameVersion,
                           NSString *accountOwner, NSArray<NSDictionary *> *requiredMods) {
    if (![NSThread isMainThread] || !NCLRRoomDigits(roomID, 8) || seat.length != 32 ||
        (code.length && !NCLRRoomDigits(code, 6)) || (ticket.length && ticket.length != 43) ||
        !NCLRRoomText(hostName, 80) || !NCLRRoomText(instanceID, 160) ||
        ![instanceHome isKindOfClass:NSString.class] || !instanceHome.isAbsolutePath ||
        (gameVersion.length && !NCLRRoomText(gameVersion, 64)) ||
        !NCLRRoomText(accountOwner, 64) ||
        ![requiredMods isKindOfClass:NSArray.class] ||
        requiredMods.count > 1024) return NO;
    NSMutableArray *clean = [NSMutableArray arrayWithCapacity:requiredMods.count];
    NSMutableSet *identifiers = [NSMutableSet setWithCapacity:requiredMods.count];
    for (id raw in requiredMods) {
        if (![raw isKindOfClass:NSDictionary.class]) return NO;
        NSDictionary *item = raw;
        NSString *identifier = NCLRString(item[@"id"]);
        NSString *version = NCLRString(item[@"version"]);
        NSString *side = NCLRString(item[@"side"]);
        if (!NCLRRoomText(identifier, 64) || !NCLRRoomText(version, 64) ||
            !([side isEqual:@"both"] || [side isEqual:@"server"]) ||
            [identifiers containsObject:identifier]) return NO;
        [identifiers addObject:identifier];
        [clean addObject:@{@"id": identifier, @"version": version, @"side": side}];
    }
    NSMutableDictionary *session = [@{
        @"room_id": roomID, @"role": @"guest", @"code": code, @"host_name": hostName,
        @"required_mods": clean,
    } mutableCopy];
    if (ticket.length) session[@"ticket"] = ticket;
    if (gameVersion.length) session[@"game_version"] = gameVersion;
    NCLRRoomPendingContext = @{@"session": session, @"instanceID": instanceID,
        @"instanceHome": instanceHome, @"gameVersion": gameVersion ?: @"",
        @"accountOwner": accountOwner, @"seat": seat};
    return YES;
}

static BOOL NCLRRequiresMicrosoftAccount(BOOL offline) {
    NSString *path = [NCLRDocuments() stringByAppendingPathComponent:@"account-settings.json"];
    NSData *data = [NSData dataWithContentsOfFile:path];
    if (!data && ![NSFileManager.defaultManager fileExistsAtPath:path]) {
        [@"{\n  \"必须使用正版账户\": true,\n  \"离线登录需要正版账户\": false\n}\n" writeToFile:path atomically:YES
                                            encoding:NSUTF8StringEncoding error:nil];
        return !offline;
    }
    id json = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    id value = [json isKindOfClass:NSDictionary.class] ? json[@"必须使用正版账户"] : nil;
    // Preserve existing explicit account policies unless an offline override is set.
    if (offline && [json isKindOfClass:NSDictionary.class] && json[@"离线登录需要正版账户"]) {
        value = json[@"离线登录需要正版账户"];
    }
    return value != (__bridge id)kCFBooleanFalse;
}

/// Offline accounts live beside the game as one JSON file each in Documents/account.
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

static NSString *NCLROfflineSkinPath(NSDictionary *profile) {
    NSString *skin = NCLRString(profile[@"skin"]);
    return skin.length ? skin : [NSBundle.mainBundle pathForResource:@"NCLRDefaultSteve" ofType:@"png"];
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
        if (!NCLRIsValidPlayerName(player)) continue;
        NSString *uuid = [[NCLRString(json[@"uuid"]) stringByReplacingOccurrencesOfString:@"-" withString:@""] lowercaseString];
        if (uuid.length != 32 || [uuid rangeOfCharacterFromSet:hexSet].location != NSNotFound) {
            uuid = NCLROfflineUUID(player);
        }
        id active = json[@"active"];
        id slim = json[@"slim"];
        [profiles addObject:@{
            @"name": player,
            @"uuid": uuid,
            @"file": name,
            @"active": @([active respondsToSelector:@selector(boolValue)] && [active boolValue]),
            @"skin": NCLROfflinePath(directory, json[@"skin"]) ?: @"",
            @"cape": NCLROfflinePath(directory, json[@"cape"]) ?: @"",
            @"slim": @([slim respondsToSelector:@selector(boolValue)] && [slim boolValue]),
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
static NSString *const kNCLRResourceMirrorKey = @"NCLRResourceUseBMCLAPI";
static NSString *const kNCLRResourceConcurrencyKey = @"NCLRResourceDownloadConcurrency";
static NSString *const kNCLRMoreServerVersionsKey = @"NCLRMoreServerVersions";

static BOOL NCLRMoreServerVersionsEnabled(void) {
    NSNumber *saved = [NSUserDefaults.standardUserDefaults objectForKey:kNCLRMoreServerVersionsKey];
    return saved == nil || saved.boolValue;
}

static NSString *const kNCLRLaunchIntroKey = @"NCLRLaunchIntroEnabled";

static BOOL NCLRLaunchIntroEnabled(void) {
    return [NSUserDefaults.standardUserDefaults boolForKey:kNCLRLaunchIntroKey];
}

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
    return (value >= 1 && value <= 64) ? value : 64;
}

static BOOL NCLRResourceMirrorEnabled(void) {
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    NSNumber *saved = [defaults objectForKey:kNCLRResourceMirrorKey];
    return saved == nil ? YES : saved.boolValue;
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

static UIColor *NCLRAccentForMode(BOOL dark) {
    return dark ? [UIColor colorWithRed:0.30 green:0.85 blue:0.68 alpha:1]
                        : [UIColor colorWithRed:0.05 green:0.39 blue:0.31 alpha:1];
}

static UIColor *NCLRAccent(void) {
    return NCLRAccentForMode(NCLRDarkMode);
}

static UIColor *NCLRConversionAccent(void) {
    if (NCLRThemeModeValue != NCLRThemeModeSystem) return NCLRAccent();
    return [UIColor colorWithDynamicProvider:^UIColor *(UITraitCollection *traits) {
        return NCLRAccentForMode(traits.userInterfaceStyle != UIUserInterfaceStyleLight);
    }];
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
    return [NCLRAuthSession token:token expiresWithin:60.0];
}

static NSString *NCLRString(id value) {
    return [value isKindOfClass:[NSString class]] ? value : nil;
}

static NSString *NCLRDocuments(void) {
    NSArray<NSString *> *paths =
        NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES);
    return paths.firstObject ?: NSTemporaryDirectory();
}

/// A user-visible switch: dropping a file into Documents (Files app, no
/// rebuild) flips a diagnostic or compatibility behaviour on one device.
static BOOL NCLRFlagFile(NSString *name) {
    return [[NSFileManager defaultManager]
        fileExistsAtPath:[NCLRDocuments() stringByAppendingPathComponent:name]];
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

// Main queue only. Keep direct play until foreground return, engine exit or
// UIKit expiration. The system determines the available background time.
static UIBackgroundTaskIdentifier NCLRGameBackgroundTask;
static NSUInteger NCLRGameBackgroundGeneration;

static void NCLRFinishGameBackground(BOOL disconnect) {
    UIBackgroundTaskIdentifier task = NCLRGameBackgroundTask;
    NCLRGameBackgroundTask = UIBackgroundTaskInvalid;
    ++NCLRGameBackgroundGeneration;
    if (disconnect) {
        [NCLRMultiplayerRoomsController finishRoom];
        if (nclr_direct_background) nclr_direct_background();
    }
    if (task != UIBackgroundTaskInvalid) {
        [UIApplication.sharedApplication endBackgroundTask:task];
    }
}

static void NCLRBeginGameBackground(void) {
    if (NCLRGameBackgroundTask != UIBackgroundTaskInvalid) return;
    NSUInteger generation = ++NCLRGameBackgroundGeneration;
    dispatch_block_t expire = ^{
        if (generation == NCLRGameBackgroundGeneration) NCLRFinishGameBackground(YES);
    };
    NCLRGameBackgroundTask = [UIApplication.sharedApplication
        beginBackgroundTaskWithName:@"NCLR game session" expirationHandler:expire];
    if (NCLRGameBackgroundTask == UIBackgroundTaskInvalid) {
        expire();
    }
}

static BOOL NCLRConfigureAudioSessionForMixing(void) {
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
        return NO;
    }
    return YES;
}

/// After a call, keyboard dictation or a route change iOS deactivates the session and stops
/// the Core Audio unit; cpal does not always report that as an error, so the engine keeps a
/// silent stream that looks healthy. Reactivating the session is not enough: the output has
/// to be opened again, which the shell asks of the engine (`horizon_ios_audio_output_changed`).
/// One request per event: several notifications can arrive for one dictation, and reopening
/// the stream each time would crackle. The engine repeats a failed open on its own.
static CFTimeInterval NCLRLastAudioRecovery = 0.0;
static NSInteger NCLRAudioRetryPending = 0;

static void NCLRRecoverGameAudio(NSString *why) {
    if (!NCLRGameAudioActive) return;
    if (NCLRAudioRetryPending > 0) return;
    CFTimeInterval now = CACurrentMediaTime();
    if (now - NCLRLastAudioRecovery < 0.25) return;
    NCLRLastAudioRecovery = now;
    if (!NCLRConfigureAudioSessionForMixing()) {
        // A call can still hold the session: one delayed retry, then the engine's own
        // two-second retry covers the rest.
        NCLRAudioRetryPending = 1;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.5 * NSEC_PER_SEC)),
                       dispatch_get_main_queue(), ^{
            NCLRAudioRetryPending = 0;
            if (!NCLRGameAudioActive) return;
            NCLRConfigureAudioSessionForMixing();
            horizon_ios_audio_output_changed();
        });
        return;
    }
    horizon_ios_audio_output_changed();
    NCLRLog(@"audio: recovered after %@", why);
}

static char NCLRCrashLogPath[PATH_MAX];

// A foreground jetsam kill gives us no exit callback. Leave a marker only
// while memory is critical, and exclude known fatal signals and clean exits.
static char NCLRPressurePath[PATH_MAX];
static atomic_bool NCLRGameRunning;
static BOOL NCLRPreviousMemoryExit;

static void NCLRClearPressureOnExit(void) {
    if (atomic_load(&NCLRGameRunning)) unlink(NCLRPressurePath);
}

/// Async-signal-safe enough for a last word: the path was copied at install
/// time, and only open/write/backtrace are used before re-raising.
static void NCLRWriteCrashAndReraise(int signalNumber) {
    NCLRClearPressureOnExit();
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

#pragma mark - Launch memory probe

// A jetsam kill or a watchdog hang leaves no FATAL in nclr-startup.log: the
// process simply disappears and engine.log stops at its last line. While the
// engine runs, a timer on a background queue records the process footprint and
// the memory the system still allows, and a timer on the main queue proves the
// main thread is still turning. The last sample before the process disappears
// then says which it was: footprint next to the limit, or a growing main_stall.
//
// Every sample is one short O_APPEND write made without Objective-C objects,
// so it reaches the file before a SIGKILL that gives no chance to flush.

static char NCLRLaunchProbePath[PATH_MAX];
static atomic_bool NCLRLaunchProbeRunning;
static atomic_uint_fast64_t NCLRLaunchProbeStartedMs;
static atomic_uint_fast64_t NCLRMainThreadBeatMs;
static atomic_uint NCLRLaunchProbeWarnings;
static atomic_bool NCLRLaunchProbeWindowClosed;
static uint32_t NCLRLaunchProbeTick;
static dispatch_source_t NCLRLaunchProbeTimer;
static dispatch_source_t NCLRMainThreadBeatTimer;
static double NCLRLaunchProbePhysicalMB;
static double NCLRLaunchProbePeakFootprintMB;
static double NCLRLaunchProbeLimitMB;

static uint64_t NCLRMonotonicMs(void) {
    return (uint64_t)(CACurrentMediaTime() * 1000.0);
}

static void NCLRLaunchProbeWrite(const char *line) {
    int descriptor = open(NCLRLaunchProbePath, O_WRONLY | O_APPEND | O_CREAT, 0644);
    if (descriptor < 0) return;
    size_t length = strlen(line);
    while (length > 0) {
        ssize_t written = write(descriptor, line, length);
        if (written <= 0) break;
        line += written;
        length -= (size_t)written;
    }
    close(descriptor);
}

typedef struct {
    double footprint_mb;
    double resident_mb;
    double available_mb;
} NCLRLaunchMemory;

/// The process's physical footprint, resident bytes and the headroom the
/// system still allows (`phys_footprint + available` is the jetsam limit).
static NCLRLaunchMemory NCLRLaunchMemoryNow(void) {
    NCLRLaunchMemory memory = {0.0, 0.0, 0.0};
    task_vm_info_data_t info;
    mach_msg_type_number_t count = TASK_VM_INFO_COUNT;
    if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&info, &count) == KERN_SUCCESS) {
        memory.footprint_mb = (double)info.phys_footprint / (1024.0 * 1024.0);
        memory.resident_mb = (double)info.resident_size / (1024.0 * 1024.0);
    }
    memory.available_mb = (double)os_proc_available_memory() / (1024.0 * 1024.0);
    return memory;
}

static pthread_mutex_t NCLRPressureLock = PTHREAD_MUTEX_INITIALIZER;
static bool NCLRPressureForeground;
static bool NCLRPressureMarked;
static uint64_t NCLRWarningUntilMs;

// Serialize the launch probe with UIKit lifecycle and warning callbacks.
// Only transitions touch disk. Zero available memory can mean unknown.
static void NCLRUpdatePressure(bool foreground, bool warning, uint64_t now, size_t available) {
    if (!foreground) NCLRWarningUntilMs = 0;
    else if (warning) NCLRWarningUntilMs = now + 5000;
    size_t threshold = (NCLRPressureMarked ? 192u : 128u) * 1024u * 1024u;
    bool critical = foreground && (now < NCLRWarningUntilMs ||
                                   (available > 0 && available <= threshold));
    if (critical == NCLRPressureMarked) return;
    if (critical) {
        int fd = open(NCLRPressurePath, O_WRONLY | O_CREAT, 0600);
        if (fd < 0) return;
        close(fd);
    } else if (unlink(NCLRPressurePath) != 0 && errno != ENOENT) {
        return;
    }
    NCLRPressureMarked = critical;
}

static void NCLRSetPressureForeground(bool foreground) {
    horizon_ios_set_game_foreground(foreground ? 1 : 0);
    pthread_mutex_lock(&NCLRPressureLock);
    NCLRPressureForeground = foreground;
    NCLRUpdatePressure(foreground, false, NCLRMonotonicMs(),
                       foreground ? os_proc_available_memory() : 0);
    pthread_mutex_unlock(&NCLRPressureLock);
}

static void NCLRSamplePressure(bool warning) {
    pthread_mutex_lock(&NCLRPressureLock);
    if (NCLRPressureForeground) {
        NCLRUpdatePressure(true, warning, NCLRMonotonicMs(), os_proc_available_memory());
    }
    pthread_mutex_unlock(&NCLRPressureLock);
}

static void NCLRLaunchProbeSample(void) {
    if (!atomic_load_explicit(&NCLRLaunchProbeRunning, memory_order_relaxed)) return;
    uint64_t now = NCLRMonotonicMs();
    uint64_t started = atomic_load_explicit(&NCLRLaunchProbeStartedMs, memory_order_relaxed);
    uint64_t beat = atomic_load_explicit(&NCLRMainThreadBeatMs, memory_order_relaxed);
    double elapsed = (double)(now - started) / 1000.0;
    double stall = (double)(now > beat ? now - beat : 0) / 1000.0;
    NCLRLaunchProbeTick++;
    // Sample densely through the first seconds, then once a second, and stop
    // before an ordinary play session fills the launcher's log.
    if (elapsed >= 60.0) {
        if (!atomic_exchange_explicit(&NCLRLaunchProbeWindowClosed, true, memory_order_relaxed)) {
            char done[256];
            int done_length = snprintf(done, sizeof(done),
                                       "%.3f launch probe: startup window closed at 60s "
                                       "peak_footprint=%.1fMB limit=%.1fMB\n",
                                       CFAbsoluteTimeGetCurrent() +
                                           kCFAbsoluteTimeIntervalSince1970,
                                       NCLRLaunchProbePeakFootprintMB, NCLRLaunchProbeLimitMB);
            if (done_length > 0) NCLRLaunchProbeWrite(done);
        }
        atomic_store_explicit(&NCLRLaunchProbeRunning, false, memory_order_relaxed);
        return;
    }
    if (elapsed >= 15.0 && (NCLRLaunchProbeTick % 4u) != 0u) return;
    NCLRLaunchMemory memory = NCLRLaunchMemoryNow();
    if (memory.footprint_mb > NCLRLaunchProbePeakFootprintMB) {
        NCLRLaunchProbePeakFootprintMB = memory.footprint_mb;
    }
    double limit = memory.available_mb > 0.0 ? memory.footprint_mb + memory.available_mb : 0.0;
    if (limit > NCLRLaunchProbeLimitMB) NCLRLaunchProbeLimitMB = limit;
    char line[512];
    int length = snprintf(
        line, sizeof(line),
        "%.3f launch probe: t=%.2fs main_stall=%.2fs footprint=%.1fMB resident=%.1fMB "
        "available=%.1fMB limit=%.1fMB physical=%.0fMB warnings=%u\n",
        CFAbsoluteTimeGetCurrent() + kCFAbsoluteTimeIntervalSince1970,
        elapsed, stall, memory.footprint_mb, memory.resident_mb, memory.available_mb,
        limit, NCLRLaunchProbePhysicalMB,
        (unsigned)atomic_load_explicit(&NCLRLaunchProbeWarnings, memory_order_relaxed));
    if (length > 0) NCLRLaunchProbeWrite(line);
}

static void NCLRLaunchProbeStart(void) {
    strlcpy(NCLRLaunchProbePath,
            NCLRStartupLogPath().fileSystemRepresentation,
            sizeof(NCLRLaunchProbePath));
    NCLRLaunchProbePhysicalMB = (double)NSProcessInfo.processInfo.physicalMemory / (1024.0 * 1024.0);
    NCLRLaunchProbePeakFootprintMB = 0.0;
    NCLRLaunchProbeLimitMB = 0.0;
    NCLRLaunchProbeTick = 0;
    atomic_store_explicit(&NCLRLaunchProbeWindowClosed, false, memory_order_relaxed);
    atomic_store_explicit(&NCLRLaunchProbeWarnings, 0u, memory_order_relaxed);
    uint64_t now = NCLRMonotonicMs();
    atomic_store_explicit(&NCLRLaunchProbeStartedMs, now, memory_order_relaxed);
    atomic_store_explicit(&NCLRMainThreadBeatMs, now, memory_order_relaxed);
    atomic_store_explicit(&NCLRLaunchProbeRunning, true, memory_order_relaxed);

    // A first sample at t=0, before the engine allocates anything: even a
    // process killed before the first timer fires leaves a baseline behind.
    NCLRLaunchProbeSample();

    dispatch_queue_t probe = dispatch_queue_create("dev.zrxmaxlnx.nclr.launch-probe",
                                                   DISPATCH_QUEUE_SERIAL);
    dispatch_source_t timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, probe);
    dispatch_source_set_timer(timer,
                              dispatch_time(DISPATCH_TIME_NOW, 250ull * NSEC_PER_MSEC),
                              250ull * NSEC_PER_MSEC, 50ull * NSEC_PER_MSEC);
    dispatch_source_set_event_handler(timer, ^{
        NCLRLaunchProbeSample();
        // Keep checking after the startup diagnostics window ends.
        NCLRSamplePressure(false);
    });
    NCLRLaunchProbeTimer = timer;
    dispatch_resume(timer);

    // The engine drives the main run loop once winit attaches to the app;
    // this timer keeps firing inside that loop and stops when the thread blocks.
    dispatch_source_t beat = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0,
                                                    dispatch_get_main_queue());
    dispatch_source_set_timer(beat,
                              dispatch_time(DISPATCH_TIME_NOW, 100ull * NSEC_PER_MSEC),
                              100ull * NSEC_PER_MSEC, 50ull * NSEC_PER_MSEC);
    dispatch_source_set_event_handler(beat, ^{
        atomic_store_explicit(&NCLRMainThreadBeatMs, NCLRMonotonicMs(), memory_order_relaxed);
    });
    NCLRMainThreadBeatTimer = beat;
    dispatch_resume(beat);
}

static void NCLRLaunchProbeStop(void) {
    atomic_store_explicit(&NCLRLaunchProbeRunning, false, memory_order_relaxed);
    if (NCLRLaunchProbeTimer) {
        dispatch_source_cancel(NCLRLaunchProbeTimer);
        NCLRLaunchProbeTimer = nil;
    }
    if (NCLRMainThreadBeatTimer) {
        dispatch_source_cancel(NCLRMainThreadBeatTimer);
        NCLRMainThreadBeatTimer = nil;
    }
    NCLRLog(@"launch probe: stopped after %.2fs peak_footprint=%.1fMB limit=%.1fMB warnings=%u",
            (double)(NCLRMonotonicMs() -
                     atomic_load_explicit(&NCLRLaunchProbeStartedMs, memory_order_relaxed)) / 1000.0,
            NCLRLaunchProbePeakFootprintMB, NCLRLaunchProbeLimitMB,
            (unsigned)atomic_load_explicit(&NCLRLaunchProbeWarnings, memory_order_relaxed));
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
    NSString *path = [NCLRInstanceHome() stringByAppendingPathComponent:@"nclr-wasm-refusals.txt"];
    NSString *text = [NSString stringWithContentsOfFile:path
                                              encoding:NSUTF8StringEncoding
                                                 error:nil];
    return [text stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
}

// The engine writes one `mod-id<TAB>reason` line when a WASM mod fails to
// initialise. Keep the reason keyed by manifest ID so the room preflight can
// distinguish a load failure from a missing or disabled file.
static NSDictionary<NSString *, NSString *> *NCLRWasmRefusals(NSString *home) {
    NSString *path = [home stringByAppendingPathComponent:@"nclr-wasm-refusals.txt"];
    NSString *text = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil];
    if (!text.length) return @{};
    NSMutableDictionary<NSString *, NSString *> *refusals = [NSMutableDictionary dictionary];
    for (NSString *line in [text componentsSeparatedByCharactersInSet:NSCharacterSet.newlineCharacterSet]) {
        if (!line.length) continue;
        NSRange tab = [line rangeOfString:@"\t"];
        if (tab.location == NSNotFound) continue;
        NSString *identifier = [line substringToIndex:tab.location];
        NSString *reason = [line substringFromIndex:NSMaxRange(tab)];
        if (identifier.length && reason.length) refusals[identifier] = reason;
    }
    return refusals;
}

static void NCLRCreateDirectory(NSString *path) {
    [[NSFileManager defaultManager] createDirectoryAtPath:path
                              withIntermediateDirectories:YES
                                               attributes:nil
                                                    error:nil];
}

static NSString *NCLRReadAccountSecret(NSString *account) {
    NSDictionary *query = @{
        (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService : kNCLRService,
        (__bridge id)kSecAttrAccount : account,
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

static BOOL NCLRWriteAccountSecret(NSString *account, NSString *value) {
    NSDictionary *query = @{
        (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService : kNCLRService,
        (__bridge id)kSecAttrAccount : account,
    };
    if (value.length == 0) {
        OSStatus status = SecItemDelete((__bridge CFDictionaryRef)query);
        return status == errSecSuccess || status == errSecItemNotFound;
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
        status = SecItemAdd((__bridge CFDictionaryRef)add, NULL);
    }
    return status == errSecSuccess;
}

static NSString *NCLRAuthRefreshKey(NSString *accountKey) {
    return [accountKey stringByAppendingString:@":microsoft-refresh"];
}

static NSString *NCLRAuthRefreshToken(NSString *accountKey) {
    return NCLRReadAccountSecret(NCLRAuthRefreshKey(accountKey));
}

static NSString *NCLRAuthCachedMicrosoftKey(NSString *accountKey) {
    return [accountKey stringByAppendingString:@":microsoft-access"];
}

static NSString *NCLRAuthCachedMicrosoftToken(NSString *accountKey) {
    return NCLRReadAccountSecret(NCLRAuthCachedMicrosoftKey(accountKey));
}

static BOOL NCLRAuthCanRenewAccount(NSString *accountKey) {
    if (NCLRAuthRefreshToken(accountKey).length) return YES;
    NSString *microsoftToken = NCLRAuthCachedMicrosoftToken(accountKey);
    return microsoftToken.length && !NCLRTokenExpired(microsoftToken);
}

#pragma mark - Models

@interface NCLRVersion : NSObject
@property (nonatomic, copy) NSString *identifier;
@property (nonatomic, copy) NSString *name;
@property (nonatomic, copy) NSString *gameVersion;
@property (nonatomic, copy) NSString *loader;
@property (nonatomic, assign) BOOL installed;
@property (nonatomic, copy) NSString *storageID;
@property (nonatomic, assign) BOOL importedPack;
@property (nonatomic, assign) BOOL useSharedResources;
@property (nonatomic, assign) BOOL useSharedKeymap;
@property (nonatomic, assign) BOOL useSharedGameSettings;
- (NSString *)javaProfile;
- (NSDictionary *)dictionary;
+ (instancetype)fromDictionary:(NSDictionary *)dictionary;
@end

@implementation NCLRVersion
- (NSDictionary *)dictionary {
    return @{
        @"identifier" : self.identifier ?: @"",
        @"name" : self.name ?: @"",
        @"gameVersion" : self.gameVersion ?: @"",
        @"loader" : self.loader ?: @"Native",
        @"installed" : @(self.installed),
        @"storageID" : self.storageID,
        @"importedPack" : @(self.importedPack),
        @"useSharedResources" : @(self.useSharedResources),
        @"useSharedKeymap" : @(self.useSharedKeymap),
        @"useSharedGameSettings" : @(self.useSharedGameSettings),
    };
}
- (NSString *)javaProfile {
    return [self.loader caseInsensitiveCompare:@"Fabric"] == NSOrderedSame
        ? self.gameVersion : nil;
}
+ (instancetype)fromDictionary:(NSDictionary *)dictionary {
    NCLRVersion *version = [[NCLRVersion alloc] init];
    version.identifier = NCLRString(dictionary[@"identifier"]) ?: @"";
    version.name = NCLRString(dictionary[@"name"]) ?: version.identifier;
    version.gameVersion = NCLRString(dictionary[@"gameVersion"]) ?: @"26.3";
    version.loader = NCLRString(dictionary[@"loader"]) ?: @"Native";
    version.installed = [dictionary[@"installed"] boolValue];
    version.importedPack = [dictionary[@"importedPack"] boolValue];
    NSString *storageID = NCLRString(dictionary[@"storageID"]);
    version.storageID = (storageID.length && [[NSUUID alloc] initWithUUIDString:storageID])
        ? storageID : NSUUID.UUID.UUIDString;
    version.useSharedResources = dictionary[@"useSharedResources"] == nil
        ? YES : [dictionary[@"useSharedResources"] boolValue];
    version.useSharedGameSettings = [dictionary[@"useSharedGameSettings"] boolValue];
    version.useSharedKeymap = dictionary[@"useSharedKeymap"] == nil
        ? YES : [dictionary[@"useSharedKeymap"] boolValue];
    return version;
}
@end


extern uint32_t horizon_ios_boot_stage(int reset);
extern uint32_t horizon_ios_menu_tasks(int reset);
extern void horizon_ios_attach_launcher(void);
extern int horizon_ios_launcher_parked(void);
extern void horizon_ios_display_hint(uint32_t hz);
extern int horizon_ios_resume_title(void);

// Keep the launcher and winit windows independent. Never take key status
// from winit or make this window a candidate for the touch bridge.
@interface NCLRLoadingWindow : UIWindow
@end
@implementation NCLRLoadingWindow
- (BOOL)canBecomeKeyWindow { return NO; }
@end

@interface NCLRGameLoading : UIViewController
@property(nonatomic, copy) dispatch_block_t didReturn;
@property(nonatomic, strong) NCLRLoadingWindow *overlay;
@property(nonatomic, strong) UILabel *status;
@property(nonatomic, strong) UILabel *count;
@property(nonatomic, strong) UILabel *elapsed;
@property(nonatomic, strong) UIProgressView *bar;
@property(nonatomic, strong) UIImageView *icon;
@property(nonatomic, strong) UIStackView *stack;
@property(nonatomic) CFTimeInterval began;
@property(nonatomic) NSInteger lastSecond;
@property(nonatomic) NSInteger stage;
@property(nonatomic) NSInteger resourceStage;
@property(nonatomic, strong) UILabel *resourceStatus;
@property(nonatomic) BOOL completed;
@property(nonatomic, copy) dispatch_block_t afterPresentation;
@property(nonatomic) BOOL firstTick;
- (void)afterFirstFrame:(dispatch_block_t)action;
- (void)presentInScene:(UIWindowScene *)scene;
- (void)refresh;
- (void)dismissLoading;
@end

@implementation NCLRGameLoading
- (BOOL)prefersStatusBarHidden { return YES; }
- (UIInterfaceOrientationMask)supportedInterfaceOrientations { return UIInterfaceOrientationMaskLandscape; }

- (UILabel *)label:(CGFloat)size weight:(UIFontWeight)weight {
    UILabel *label = [UILabel new];
    label.font = [UIFont systemFontOfSize:size weight:weight];
    label.textColor = NCLRSidebarSelectedForeground();
    label.textAlignment = NSTextAlignmentCenter;
    label.adjustsFontSizeToFitWidth = YES;
    label.minimumScaleFactor = .72;
    return label;
}

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = NCLRDarkMode ? [UIColor colorWithRed:.045 green:.075 blue:.077 alpha:1]
                                             : [UIColor colorWithRed:.95 green:.98 blue:.97 alpha:1];
    UIImage *image = [UIImage imageNamed:NCLRDarkMode ? @"BrandIconDark" : @"BrandIcon"];
    if (!image) image = [UIImage imageNamed:@"BrandIcon"];
    // Crop the actual pixels before scaling. UIImageView may replace its layer
    // contents during layout, so do not rely on a custom contentsRect.
    CGImageRef source = image.CGImage;
    if (source) {
        CGRect bounds = CGRectMake(0, 0, CGImageGetWidth(source), CGImageGetHeight(source));
        CGFloat inset = round(MIN(bounds.size.width, bounds.size.height) * .035);
        CGImageRef crop = CGImageCreateWithImageInRect(source, CGRectInset(bounds, inset, inset));
        if (crop) {
            image = [UIImage imageWithCGImage:crop scale:image.scale orientation:image.imageOrientation];
            CGImageRelease(crop);
        }
    }
    self.icon = [[UIImageView alloc] initWithImage:image];
    self.icon.contentMode = UIViewContentModeScaleAspectFit;
    self.icon.layer.cornerCurve = kCACornerCurveCircular;
    self.icon.clipsToBounds = YES;
    UILabel *brand = [self label:13 weight:UIFontWeightBold];
    brand.attributedText = [[NSAttributedString alloc] initWithString:@"NCLR" attributes:@{NSKernAttributeName:@4}];
    self.status = [self label:20 weight:UIFontWeightSemibold];
    self.count = [self label:13 weight:UIFontWeightMedium];
    self.elapsed = [self label:13 weight:UIFontWeightMedium];
    self.resourceStatus = [self label:13 weight:UIFontWeightRegular];
    self.resourceStatus.textColor = self.count.textColor = self.elapsed.textColor = NCLRSidebarUnselectedForeground();
    self.elapsed.font = [UIFont monospacedDigitSystemFontOfSize:13 weight:UIFontWeightMedium];
    self.count.textAlignment = NSTextAlignmentLeft;
    self.elapsed.textAlignment = NSTextAlignmentRight;
    self.bar = [[UIProgressView alloc] initWithProgressViewStyle:UIProgressViewStyleDefault];
    self.bar.progressTintColor = NCLRAccent();
    self.bar.trackTintColor = [NCLRAccent() colorWithAlphaComponent:.16];
    UIStackView *row = [[UIStackView alloc] initWithArrangedSubviews:@[self.count,self.elapsed]];
    row.distribution = UIStackViewDistributionFillEqually;
    UIView *slot = [UIView new];
    [slot addSubview:self.icon];
    self.stack = [[UIStackView alloc] initWithArrangedSubviews:@[slot,brand,self.status,self.resourceStatus,self.bar,row]];
    self.stack.axis = UILayoutConstraintAxisVertical;
    self.stack.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:self.stack];
    UILayoutGuide *safe = self.view.safeAreaLayoutGuide;
    NSLayoutConstraint *width = [self.stack.widthAnchor constraintEqualToConstant:380];
    width.priority = UILayoutPriorityDefaultHigh;
    [NSLayoutConstraint activateConstraints:@[
        width, [self.stack.widthAnchor constraintLessThanOrEqualToAnchor:safe.widthAnchor multiplier:.76],
        [self.stack.centerXAnchor constraintEqualToAnchor:safe.centerXAnchor],
        [self.stack.centerYAnchor constraintEqualToAnchor:safe.centerYAnchor],
        [slot.heightAnchor constraintEqualToAnchor:self.stack.heightAnchor multiplier:.34],
        [self.bar.heightAnchor constraintEqualToConstant:5]
    ]];
    self.stack.spacing = 11;
    [self.stack setCustomSpacing:17 afterView:brand];
    [self.stack setCustomSpacing:6 afterView:self.status];
    if (!UIAccessibilityIsReduceMotionEnabled()) {
        CABasicAnimation *floatUp = [CABasicAnimation animationWithKeyPath:@"transform.translation.y"];
        floatUp.fromValue = @0;
        floatUp.toValue = @(-6);
        floatUp.duration = 1.1;
        floatUp.autoreverses = YES;
        floatUp.repeatCount = HUGE_VALF;
        floatUp.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseInEaseOut];
        [self.icon.layer addAnimation:floatUp forKey:@"float"];
    }
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    CGRect slot = self.icon.superview.bounds;
    CGFloat side = MIN(CGRectGetWidth(slot), CGRectGetHeight(slot));
    self.icon.bounds = CGRectMake(0,0,side,side);
    self.icon.center = CGPointMake(CGRectGetMidX(slot),CGRectGetMidY(slot));
    self.icon.layer.cornerRadius = side * .28;
}

- (void)presentInScene:(UIWindowScene *)scene {
    if (!scene) return;
    horizon_ios_boot_stage(1);
    horizon_ios_menu_tasks(1);
    self.began = CACurrentMediaTime();
    self.lastSecond = self.stage = self.resourceStage = -1;
    self.overlay = [[NCLRLoadingWindow alloc] initWithWindowScene:scene];
    self.overlay.windowLevel = UIWindowLevelNormal + 2;
    self.overlay.overrideUserInterfaceStyle = NCLRThemeOverrideStyle();
    self.overlay.rootViewController = self;
    self.overlay.hidden = NO;
    [self loadViewIfNeeded];
    [self refresh];
    [self.overlay layoutIfNeeded];
    [self.view layoutIfNeeded];
}

// Let UIKit commit the overlay before winit takes the main thread. The first
// display callback can precede the commit, so wait for the following refresh.
- (void)afterFirstFrame:(dispatch_block_t)action {
    self.afterPresentation = action;
    CADisplayLink *link = [CADisplayLink displayLinkWithTarget:self selector:@selector(presentationTick:)];
    [link addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
}

- (void)presentationTick:(CADisplayLink *)link {
    if (!self.firstTick) {
        self.firstTick = YES;
        return;
    }
    [link invalidate];
    dispatch_block_t action = self.afterPresentation;
    self.afterPresentation = nil;
    if (!action) return;
    // Run outside display delivery and the dispatch queue: winit pumps its own loop.
    CFRunLoopRef loop = CFRunLoopGetMain();
    CFRunLoopPerformBlock(loop, kCFRunLoopDefaultMode, action);
    CFRunLoopWakeUp(loop);
}

- (void)refresh {
    if (!self.overlay) return;
    NSInteger seconds = (NSInteger)(CACurrentMediaTime() - self.began);
    if (self.completed) return;
    NSInteger resource = horizon_ios_boot_stage(0);
    if (resource >= 11) {
        self.completed = YES;
        // The engine also releases the overlay on errors and synchronous starts.
        if (!(horizon_ios_menu_tasks(0) & (1u << 9))) {
            [self dismissLoading];
            return;
        }
        self.status.text = @"主菜单已就绪";
        self.resourceStatus.text = @"正在进入游戏";
        self.count.text = @"已完成  10 / 10  ·  100%";
        [self.bar setProgress:1 animated:NO];
        [UIView animateWithDuration:UIAccessibilityIsReduceMotionEnabled() ? 0 : .18
                         animations:^{ self.view.alpha = 0; }
                         completion:^(BOOL finished) { [self dismissLoading]; }];
        return;
    }
    uint32_t tasks = horizon_ios_menu_tasks(0) & 0x1ffu;
    if (seconds != self.lastSecond) {
        self.lastSecond = seconds;
        self.elapsed.text = [NSString stringWithFormat:@"已用时  %02ld:%02ld", (long)seconds/60, (long)seconds%60];
        if (seconds >= 15) {
            if (![self.view viewWithTag:6001]) {
                UIButton *skip = [UIButton buttonWithType:UIButtonTypeSystem];
                skip.tag = 6001;
                skip.tintColor = NCLRAccent();
                [skip setTitle:@"查看游戏画面" forState:UIControlStateNormal];
                [skip addTarget:self action:@selector(dismissLoading) forControlEvents:UIControlEventTouchUpInside];
                skip.translatesAutoresizingMaskIntoConstraints = NO;
                [self.view addSubview:skip];
                [NSLayoutConstraint activateConstraints:@[
                    [skip.trailingAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.trailingAnchor constant:-16],
                    [skip.topAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.topAnchor constant:6]
                ]];
            }
        }
    }
    if (resource != self.resourceStage) {
        self.resourceStage = resource;
        NSArray<NSString *> *lines = @[@"正在启动游戏引擎", @"后台 · 准备基础资源",
            @"后台 · 游戏资源已读取", @"后台 · 方块数据已读取", @"后台 · 核心数据已就绪",
            @"后台 · 资源表已生成", @"后台 · 正在绑定碰撞数据", @"后台 · 正在加载物品",
            @"后台 · 正在加载合成配方", @"后台 · 正在整理世界资源", @"后台 · 世界资源已就绪"];
        self.resourceStatus.text = lines[resource];
    }
    if ((NSInteger)tasks == self.stage) return;
    self.stage = tasks;
    // The atlas, panorama and graphics device can finish in any order.
    NSArray<NSString *> *pending = @[@"正在读取启动配置", @"正在加载模组", @"正在初始化游戏组件",
        @"正在启动资源加载器", @"正在解析资源包", @"正在加载菜单全景图", @"正在构建界面图集",
        @"正在初始化渲染器", @"正在上传菜单纹理", @"正在绘制主菜单首帧"];
    NSUInteger index = 0;
    while (index < 9 && (tasks & (1u << index))) index++;
    self.status.text = pending[index];
    unsigned done = __builtin_popcount(tasks);
    self.count.text = [NSString stringWithFormat:@"已完成  %u / 10  ·  %u%%", done, done * 10];
    [self.bar setProgress:done / 10.0f animated:!UIAccessibilityIsReduceMotionEnabled()];
    UIAccessibilityPostNotification(UIAccessibilityAnnouncementNotification, self.status.text);
}

- (void)dismissLoading {
    NCLRLoadingWindow *window = self.overlay;
    self.overlay = nil;
    window.hidden = YES;
    window.rootViewController = nil;
}
@end

@class NCLRDisplayCadence;
// Retained by the one display link until winit actually returns. Pausing the
// link stops polling on the launcher without installing a second run loop.
static __weak NCLRDisplayCadence *NCLRActiveGame;
static void NCLRShowLauncher(NCLRDisplayCadence *cadence, CADisplayLink *link);

@interface NCLRDisplayCadence : NSObject
@property(nonatomic, weak) CADisplayLink *display;
@property(nonatomic) NSInteger displayHz;
@property(nonatomic) BOOL allowsFastMotion;
@property(nonatomic) CFTimeInterval motionUntil;
- (void)noteMotion;
@property(nonatomic, weak) UIWindow *launcher;
@property(nonatomic, weak) UIWindow *game;
@property(nonatomic, copy) dispatch_block_t didReturn;
@property(nonatomic, strong) NCLRGameLoading *loading;
- (void)displayTick:(CADisplayLink *)link;
@end

// UIKit reports the maximum supported refresh, including rates other than 60/120.
// Low Power Mode caps presentation at 60 Hz. 259 is the highest finite cap the
// engine's frame limiter encodes; the player's manual cap is never changed here.
static NSInteger NCLRDisplayHz(UIScreen *screen) {
    NSInteger hz = screen.maximumFramesPerSecond;
    if (hz < 1) hz = 60;
    if (NSProcessInfo.processInfo.isLowPowerModeEnabled) hz = MIN(hz, 60);
    return MIN(hz, 259);
}
@implementation NCLRDisplayCadence
// Only the display link's hint changes. The engine's manual frame limit,
// interpolation and display Hz input remain independent of gesture timing.
- (void)applyRange {
    NSInteger hz = self.displayHz;
    NSInteger minimum = self.motionUntil > 0 ? 80 : MIN(30, hz);
    self.display.preferredFrameRateRange = CAFrameRateRangeMake(minimum, hz, hz);
}
- (void)noteMotion {
    if (!self.allowsFastMotion) return;
    BOOL starting = self.motionUntil == 0;
    // Bridge brief gaps between touch samples without toggling on each move.
    self.motionUntil = CACurrentMediaTime() + 0.25;
    if (starting) [self applyRange];
}
- (void)refreshDisplay:(NSNotification *)note {
    if (!NSThread.isMainThread) {
        dispatch_async(dispatch_get_main_queue(), ^{ [self refreshDisplay:nil]; });
        return;
    }
    if (!self.display) return;
    NSInteger hz = NCLRDisplayHz(self.game.screen ?: self.launcher.screen);
    self.displayHz = hz;
    self.allowsFastMotion = hz >= 120 &&
        NSProcessInfo.processInfo.thermalState < NSProcessInfoThermalStateSerious;
    if (!self.allowsFastMotion || self.motionUntil <= CACurrentMediaTime()) self.motionUntil = 0;
    [self applyRange];
    horizon_ios_display_hint((uint32_t)hz);
}
- (void)displayTick:(CADisplayLink *)link {
    if (self.motionUntil > 0 && link.timestamp >= self.motionUntil) {
        self.motionUntil = 0;
        [self applyRange];
    }
    if (self.loading) {
        [self.loading refresh];
        if (!self.loading.overlay) self.loading = nil;
    }
    [NCLRMenuRuntime tick:self.launcher.windowScene];
    if (!link.paused && horizon_ios_launcher_parked()) NCLRShowLauncher(self, link);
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
// The motion path reads these mirrors of the launcher input preferences.
static BOOL NCLRMouseInvertX = NO;
static BOOL NCLRMouseInvertY = NO;
static BOOL NCLRMouseSwapAxes = NO;
static CGFloat NCLRMouseSensitivity = 1.5;
static CGFloat NCLRVirtualSpeed = 1.0;
typedef NS_ENUM(NSInteger, NCLRMouseCursorStyle) {
    NCLRMouseCursorDot,
    NCLRMouseCursorSystem,
    NCLRMouseCursorCustom,
};

/// L54's virtual-mouse drag mode: a one-finger drag outside the touch
/// controls turns the view through the mouse path while the on-screen
/// controls stay alive. Enabled from the saved preference or the
/// `virtual-mouse.txt` flag in Documents.
static BOOL NCLRVirtualMouseMode = NO;

/// Whether the touch controls tick the phone's haptics: on unless the keymap
/// says `touchHaptics: false`. Read once per game start, like the touch layout.
static BOOL NCLRTouchHapticsPreference(void) {
    NSData *data = [NSData dataWithContentsOfFile:
        [NCLRInstanceConfigHome() stringByAppendingPathComponent:@"keymap.json"]];
    id json = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    if (![json isKindOfClass:NSDictionary.class]) return YES;
    NSNumber *enabled = json[@"touchHaptics"];
    return [enabled isKindOfClass:NSNumber.class] ? enabled.boolValue : YES;
}

/// A window that resigned key stops the engine's mouse-look events until it
/// becomes key again. iOS can leave the game window resigned with nothing
/// taking its place after system UI or returning from the background, so a
/// visible window is made key when no window holds the key.
static void NCLRRestoreVisibleKeyWindow(void) {
    if (UIApplication.sharedApplication.applicationState != UIApplicationStateActive) return;
    UIWindow *candidate = nil;
    BOOL anyKey = NO;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (window.hidden || window.alpha < 0.01 || !window.userInteractionEnabled) continue;
            if (window.isKeyWindow) anyKey = YES;
            if (!candidate && window.canBecomeKeyWindow) candidate = window;
        }
    }
    if (!anyKey && candidate) {
        [candidate makeKeyWindow];
    }
}

typedef NS_ENUM(NSInteger, NCLRInputRoute) {
    NCLRInputRouteLegacyPhone,
    NCLRInputRouteModernPhone,
    NCLRInputRoutePad,
    NCLRInputRouteDefault,
};

static NCLRInputRoute NCLRInputRouteForDevice(UIUserInterfaceIdiom idiom, NSOperatingSystemVersion version) {
    if (idiom == UIUserInterfaceIdiomPad) return NCLRInputRoutePad;
    if (idiom != UIUserInterfaceIdiomPhone) return NCLRInputRouteDefault;
    if (version.majorVersion <= 18) return NCLRInputRouteLegacyPhone;
    if (version.majorVersion >= 26) return NCLRInputRouteModernPhone;
    return NCLRInputRouteDefault;
}

static NCLRInputRoute NCLRCurrentInputRoute(void) {
    static NCLRInputRoute route;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        NSOperatingSystemVersion version = NSProcessInfo.processInfo.operatingSystemVersion;
        route = NCLRInputRouteForDevice(UIDevice.currentDevice.userInterfaceIdiom, version);
        NCLRLog(@"input: keyboard/mouse route=%ld iOS=%ld.%ld.%ld", (long)route,
                (long)version.majorVersion, (long)version.minorVersion, (long)version.patchVersion);
    });
    return route;
}

static BOOL NCLRUsesPhoneMouseCapture(void) {
    return NCLRCurrentInputRoute() == NCLRInputRouteLegacyPhone;
}

/// iPadOS 18 and older use the same window-level touch dispatch as an iPhone
/// of that generation. winit's run loop cannot be entered from inside UIKit's
/// own touch dispatch, and the transparent overlay must forward a finger
/// before UIKit delivers it. Pointer lock, hover and the Escape responder
/// stay on the iPad route.
static BOOL NCLRLegacyTouchDispatch(void) {
    NCLRInputRoute route = NCLRCurrentInputRoute();
    if (route == NCLRInputRouteLegacyPhone) return YES;
    if (route != NCLRInputRoutePad) return NO;
    return NSProcessInfo.processInfo.operatingSystemVersion.majorVersion <= 18;
}

static NSString *NCLRActiveTouchController(void);

/// Horizon PE's model first: winit's own view receives the fingers, as it does
/// on every other platform. The transparent overlay is the fallback for a
/// device whose game view truly gets none, and only `force-touch-bridge.txt`
/// installs it. `disable-touch-bridge.txt` still wins for a clean comparison.
static BOOL NCLRNeedsTouchBridge(void) {
    static BOOL enabled;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        enabled = NO;
        if (NCLRFlagFile(@"force-touch-bridge.txt")) {
            enabled = YES;
        }
        if (NCLRFlagFile(@"disable-touch-bridge.txt")) {
            enabled = NO;
        }
        // The native synthesizer owns world touches itself. Keep the legacy
        // forwarding window out of its way; menus still use winit directly.
        if (NCLRKeyMouseSynthEnabled() && NCLRSynthRelayActive()) {
            enabled = NO;
        }
        NCLRLog(@"touch bridge: %s (iOS %ld legacy=%d)", enabled ? "overlay" : "winit view",
                (long)NSProcessInfo.processInfo.operatingSystemVersion.majorVersion,
                NCLRLegacyTouchDispatch());
    });
    return enabled;
}

@interface NCLRTouchOverlayWindow : UIWindow
@end

@implementation NCLRTouchOverlayWindow
- (BOOL)canBecomeKeyWindow {
    return NO;
}
@end

static void NCLRLogLegacyTouchEvent(UIEvent *event, UIWindow *overlay, UIWindow *gameWindow, NSString *stage) {
    NSUInteger overlayTouches = overlay ? [event touchesForWindow:overlay].count : 0;
    for (UITouch *touch in event.allTouches) {
        if (touch.phase != UITouchPhaseBegan) continue;
        UIWindow *window = touch.window;
        CGPoint point = overlay ? [touch locationInView:overlay] : CGPointZero;
        NCLRLog(@"touch diag: %@ t=%.6f type=%ld window=%@ overlayMatch=%d gameMatch=%d view=%@ overlayPresent=%d overlayHidden=%d overlayHitBounds=%d overlayTouches=%lu",
                stage, touch.timestamp, (long)touch.type, NSStringFromClass(window.class) ?: @"none",
                overlay && window == overlay, gameWindow && window == gameWindow,
                NSStringFromClass(touch.view.class) ?: @"none", overlay != nil, overlay.hidden,
                overlay && CGRectContainsPoint(overlay.bounds, point), (unsigned long)overlayTouches);
    }
}

/// The overlay is the touch target. Its view receives each finger directly
/// and forwards it to the game without waiting for a gesture recognizer.
@interface NCLRTouchForwarder : UIView
@property (nonatomic, weak) UIView *gameView;
@property (nonatomic, strong) NSMutableSet<NSNumber *> *activeTouches;
@property (nonatomic, copy) NSSet<UITouch *> *preDispatchedTouches;
@property (nonatomic, strong) UITouch *mouseContact;
@property (nonatomic, strong) NSHashTable<UITouch *> *mouseContacts;
/// The shared mouse-contact table, read here for the iPad route that shares
/// the window-level dispatch without the legacy phone's event filter.
@property (nonatomic, strong) NSHashTable<UITouch *> *sharedMouseContacts;
@property (nonatomic, assign) BOOL loggedLegacyTouch;
- (void)logLegacyTouchResult:(NSString *)result touch:(UITouch *)touch phase:(NSInteger)phase;
- (void)dispatchLegacyTouchEvent:(UIEvent *)event;
- (void)cancelActiveTouches;
@end

@implementation NCLRTouchForwarder
- (instancetype)initWithFrame:(CGRect)frame {
    self = [super initWithFrame:frame];
    if (self) {
        self.backgroundColor = UIColor.clearColor;
        self.multipleTouchEnabled = YES;
        _activeTouches = [NSMutableSet set];
    }
    return self;
}

- (void)logLegacyTouchResult:(NSString *)result touch:(UITouch *)touch phase:(NSInteger)phase {
    if (phase != 0 || !NCLRLegacyTouchDispatch() || !NCLRHardwareGameActive) return;
    static NSUInteger directLogs, otherLogs;
    NSUInteger *count = touch.type == UITouchTypeDirect ? &directLogs : &otherLogs;
    if (*count >= 24) return;
    *count += 1;
    NCLRLog(@"touch diag: bridge %@ t=%.6f type=%ld", result, touch.timestamp, (long)touch.type);
}

- (void)forwardTouches:(NSSet<UITouch *> *)touches phase:(NSInteger)phase {
    UIView *view = self.gameView;
    if (!view) {
        for (UITouch *touch in touches) [self logLegacyTouchResult:@"no game view" touch:touch phase:phase];
        return;
    }
    // The game view may draw at a lower factor than the panel (the 2x cap
    // in winit); touches must arrive in the framebuffer pixels the engine
    // keeps, not in panel pixels.
    CGFloat scale = view.contentScaleFactor;
    if (scale <= 0.0) scale = 1.0;
    for (UITouch *touch in touches) {
        // Indirect pointer clicks are handled by the hardware mouse path. iPadOS
        // 18 and older on the Pad route share this dispatch without the legacy
        // phone's `consumePhoneMouseTouchEvent` filter, so a trackpad or mouse
        // click must not reach the touch layer here.
        if (touch.type != UITouchTypeDirect && touch.type != UITouchTypePencil) {
            [self logLegacyTouchResult:@"indirect contact" touch:touch phase:phase];
            continue;
        }
        if (touch == self.mouseContact || [self.mouseContacts containsObject:touch] ||
            [self.sharedMouseContacts containsObject:touch]) {
            [self logLegacyTouchResult:@"mouse contact" touch:touch phase:phase];
            continue;
        }
        if ([self.preDispatchedTouches containsObject:touch]) {
            [self logLegacyTouchResult:@"already dispatched" touch:touch phase:phase];
            continue;
        }
        NSNumber *key = @(0x8000000000000000ULL | (uint64_t)(uintptr_t)touch);
        BOOL active = [self.activeTouches containsObject:key];
        if (phase == 0) {
            if (active) {
                [self logLegacyTouchResult:@"already active" touch:touch phase:phase];
                continue;
            }
            [self.activeTouches addObject:key];
        } else {
            if (!active) continue;
            if (phase == 2 || phase == 3) [self.activeTouches removeObject:key];
        }
        CGPoint point = [touch locationInView:view];
        horizon_ios_touch(key.unsignedLongLongValue, phase, point.x * scale, point.y * scale);
        [self logLegacyTouchResult:@"sent to Rust" touch:touch phase:phase];
    }
}

- (void)dispatchLegacyTouchEvent:(UIEvent *)event {
    UIWindow *overlay = self.window;
    if (!overlay || overlay.hidden || event.type != UIEventTypeTouches) return;
    NSSet<UITouch *> *touches = [event touchesForWindow:overlay];
    if (touches.count == 0) return;
    UIWindow *gameWindow = self.gameView.window;
    if (gameWindow && !gameWindow.isKeyWindow) [gameWindow makeKeyWindow];
    for (UITouch *touch in touches) {
        switch (touch.phase) {
            case UITouchPhaseBegan:
                [self forwardTouches:[NSSet setWithObject:touch] phase:0];
                if (!self.loggedLegacyTouch && touch.type == UITouchTypeDirect) {
                    self.loggedLegacyTouch = YES;
                    NCLRLog(@"input: forwarded legacy overlay touch (key=%d)", gameWindow.isKeyWindow);
                }
                break;
            case UITouchPhaseMoved: [self forwardTouches:[NSSet setWithObject:touch] phase:1]; break;
            case UITouchPhaseEnded: [self forwardTouches:[NSSet setWithObject:touch] phase:2]; break;
            case UITouchPhaseCancelled: [self forwardTouches:[NSSet setWithObject:touch] phase:3]; break;
            default: break;
        }
    }
    // UIKit still dispatches the event. The overlay responders skip only the
    // contacts already forwarded for this dispatch.
    self.preDispatchedTouches = touches;
}

- (void)cancelActiveTouches {
    NSSet<NSNumber *> *active = [self.activeTouches copy];
    [self.activeTouches removeAllObjects];
    for (NSNumber *key in active) {
        horizon_ios_touch(key.unsignedLongLongValue, 3, 0.0, 0.0);
    }
}

- (void)touchesBegan:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    UIWindow *window = self.gameView.window;
    if (window && !window.isKeyWindow) [window makeKeyWindow];
    [self forwardTouches:touches phase:0];
}

- (void)touchesMoved:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self forwardTouches:touches phase:1];
}

- (void)touchesEnded:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self forwardTouches:touches phase:2];
}

- (void)touchesCancelled:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    (void)event;
    [self forwardTouches:touches phase:3];
}
@end

/// The shell publishes the saved mode. Horizon owns virtual pointer contacts,
/// menu buttons and scrolling through the same raw-touch route as its controls.
@interface NCLRVirtualMouse : NSObject
+ (instancetype)shared;
- (void)start;
- (void)stop;
- (void)attach;
- (void)refresh;
@end

/// Horizon PE's two-finger scroll, for the screens that take touches. A
/// menu's wheel could otherwise only come from a real wheel, so a finger
/// could not list past the first screenful (the merchant's later offers,
/// the world list, the recipe book). Two fingers scroll; one finger is
/// still the menu cursor.
@interface NCLRMenuWheel : NSObject <UIGestureRecognizerDelegate>
@property (nonatomic, strong) UIPanGestureRecognizer *pan;
@property (nonatomic, weak) UIWindow *host;
@property (nonatomic, assign) CGFloat x;
@property (nonatomic, assign) CGFloat y;
+ (instancetype)shared;
- (void)refresh;
@end

// Stable bridge flags. Rust translates these to Horizon's positional buttons.
typedef NS_OPTIONS(uint32_t, NCLRGamepadButtons) {
    NCLRGamepadSouth = 1u << 0,
    NCLRGamepadEast = 1u << 1,
    NCLRGamepadWest = 1u << 2,
    NCLRGamepadNorth = 1u << 3,
    NCLRGamepadLeftBumper = 1u << 4,
    NCLRGamepadRightBumper = 1u << 5,
    NCLRGamepadSelect = 1u << 8,
    NCLRGamepadStart = 1u << 9,
    NCLRGamepadLeftStick = 1u << 10,
    NCLRGamepadRightStick = 1u << 11,
    NCLRGamepadUp = 1u << 12,
    NCLRGamepadDown = 1u << 13,
    NCLRGamepadLeft = 1u << 14,
    NCLRGamepadRight = 1u << 15,
};

typedef NS_ENUM(int, NCLRGamepadFamily) {
    NCLRGamepadNone,
    NCLRGamepadXbox,
    NCLRGamepadPlayStation,
    NCLRGamepadNintendo,
    NCLRGamepadDualShock4,
    NCLRGamepadDualShock3,
    NCLRGamepadSteam,
    NCLRGamepadGeneric,
};

typedef NS_ENUM(NSInteger, NCLRGamepadProfileKind) {
    NCLRGamepadProfileKindNone,
    NCLRGamepadProfileKindExtended,
    NCLRGamepadProfileKindLegacy,
    NCLRGamepadProfileKindMicro,
};

static NCLRGamepadProfileKind NCLRGamepadKind;
static GCController *NCLRGamepadController;
static GCExtendedGamepad *NCLRGamepadProfile;
static GCGamepad *NCLRLegacyGamepadProfile;
static GCMicroGamepad *NCLRMicroGamepadProfile;
static BOOL NCLRGamepadSuspended;
// Track UIKit contacts independently of the game view. A window transition
// can swallow touchesEnded, and a weak entry disappears if UIKit discards it.
static NSHashTable<UITouch *> *NCLRGameContacts;

static void NCLRObserveGameTouches(UIEvent *event) {
    if (!NCLRHardwareGameActive || event.type != UIEventTypeTouches) return;
    if (!NCLRGameContacts) NCLRGameContacts = [NSHashTable weakObjectsHashTable];
    BOOL moving = NO;
    for (UITouch *touch in event.allTouches) {
        if (touch.type != UITouchTypeDirect && touch.type != UITouchTypePencil) continue;
        if (touch.phase == UITouchPhaseEnded || touch.phase == UITouchPhaseCancelled) {
            [NCLRGameContacts removeObject:touch];
        } else {
            [NCLRGameContacts addObject:touch];
            moving |= touch.phase == UITouchPhaseMoved;
        }
    }
    if (moving) [NCLRActiveGame noteMotion];
    horizon_ios_set_touches_idle(NCLRGameContacts.anyObject == nil);
}

/// Bumped whenever the pad the game reads changes, or the pad goes away. A
/// Core Haptics engine belongs to one controller, so an engine from an older
/// generation is thrown away rather than played on a pad nobody holds.
static uint64_t NCLRGamepadGeneration;
/// Refreshes in a row with no controller. A Bluetooth pad can drop out of
/// GameController for a moment while it rekeys; keeping the last pad for a few
/// ticks is better than flapping the touch controls and the pad UI for it.
static NSInteger NCLRGamepadMissTicks;
/// When wireless discovery was last asked with no controller listed, and how
/// many controllers the system reported last. GameController can miss a pad
/// that connects while the list is empty, so discovery is retried every few
/// seconds until one appears, and the count is logged when it changes.
static NSTimeInterval NCLRGamepadLastDiscovery;
static NSInteger NCLRGamepadListedCount = -1;

/// iOS gives a game pad no motor call: a DualSense/DualShock plays haptics
/// through Core Haptics, one engine per controller. The engine queues a pulse
/// (intensity, milliseconds) and this plays it.
@interface NCLRPadHaptics : NSObject
@property (nonatomic, strong) CHHapticEngine *engine;
@property (nonatomic, weak) GCController *controller;
/// The pad selection this engine was built for.
@property (nonatomic, assign) uint64_t generation;
+ (void)playPendingPulseForController:(GCController *)controller generation:(uint64_t)generation;
+ (void)stop;
@end

@implementation NCLRPadHaptics

+ (instancetype)shared {
    static NCLRPadHaptics *haptics;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ haptics = [[NCLRPadHaptics alloc] init]; });
    return haptics;
}

/// Throw the engine away without starting anything. The next pulse builds one
/// for the pad it is played on, which is what keeps a controller that went
/// away, or a media server that restarted, from leaving a dead engine behind.
- (void)discardEngine {
    self.engine.stoppedHandler = nil;
    self.engine.resetHandler = nil;
    [self.engine stopWithCompletionHandler:nil];
    self.engine = nil;
    self.controller = nil;
    self.generation = 0;
}

/// Core Haptics reports a stopped or reset engine on its own queue. Only mark
/// the engine unusable here; recovery happens on the next pulse, on the main
/// thread, for whichever pad is current then.
- (void)installHandlers {
    __weak NCLRPadHaptics *weakSelf = self;
    __weak CHHapticEngine *weakEngine = self.engine;
    dispatch_block_t discardStoppedEngine = ^{
        dispatch_async(dispatch_get_main_queue(), ^{
            NCLRPadHaptics *haptics = weakSelf;
            CHHapticEngine *engine = weakEngine;
            if (engine && haptics.engine == engine) [haptics discardEngine];
        });
    };
    self.engine.stoppedHandler = ^(CHHapticEngineStoppedReason reason) {
        (void)reason;
        discardStoppedEngine();
    };
    self.engine.resetHandler = discardStoppedEngine;
}

+ (void)playPendingPulseForController:(GCController *)controller generation:(uint64_t)generation {
    uint64_t pulse = horizon_ios_take_rumble();
    if (pulse == 0) return;
    NCLRPadHaptics *haptics = [self shared];
    // A pad without haptics takes the pulse and nothing else: no engine is
    // built (or kept) for it.
    if (!controller || !controller.haptics) {
        [haptics discardEngine];
        return;
    }
    if (haptics.engine && (haptics.controller != controller || haptics.generation != generation)) {
        [haptics discardEngine];
    }
    NSError *error = nil;
    if (!haptics.engine) {
        CHHapticEngine *engine = [controller.haptics createEngineWithLocality:GCHapticsLocalityDefault];
        if (!engine) return;
        haptics.engine = engine;
        haptics.controller = controller;
        haptics.generation = generation;
        [haptics installHandlers];
        if (![engine startAndReturnError:&error]) {
            NCLRLog(@"gamepad: haptics refused to start: %@", error.localizedDescription);
            [haptics discardEngine];
            return;
        }
    }
    float intensity = (float)(pulse & 0xFFFFu) / 65535.0f;
    UInt32 millis = (UInt32)((pulse >> 16) & 0xFFFFu);
    if (millis == 0) millis = 100;
    CHHapticEventParameter *strength =
        [[CHHapticEventParameter alloc] initWithParameterID:CHHapticEventParameterIDHapticIntensity
                                                      value:intensity];
    CHHapticEventParameter *sharpness =
        [[CHHapticEventParameter alloc] initWithParameterID:CHHapticEventParameterIDHapticSharpness
                                                      value:0.4f];
    CHHapticEvent *event =
        [[CHHapticEvent alloc] initWithEventType:CHHapticEventTypeHapticContinuous
                                     parameters:@[strength, sharpness]
                                   relativeTime:0
                                       duration:(NSTimeInterval)millis / 1000.0];
    CHHapticPattern *pattern = [[CHHapticPattern alloc] initWithEvents:@[event]
                                                           parameters:@[]
                                                                error:&error];
    if (!pattern) return;
    id<CHHapticPatternPlayer> player = [haptics.engine createPlayerWithPattern:pattern error:&error];
    // An engine that stopped between the check above and here refuses the
    // player; drop it so the next pulse starts a fresh one.
    if (!player) {
        [haptics discardEngine];
        return;
    }
    if (![player startAtTime:0 error:&error]) {
        NCLRLog(@"gamepad: haptics refused the pulse: %@", error.localizedDescription);
        [haptics discardEngine];
    }
}

+ (void)stop {
    [[self shared] discardEngine];
}
@end

static NCLRGamepadProfileKind NCLRGamepadKindForController(GCController *controller) {
    if (!controller) return NCLRGamepadProfileKindNone;
    if (controller.extendedGamepad) return NCLRGamepadProfileKindExtended;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    if (controller.gamepad) return NCLRGamepadProfileKindLegacy;
#pragma clang diagnostic pop
    if (controller.microGamepad) return NCLRGamepadProfileKindMicro;
    return NCLRGamepadProfileKindNone;
}

static NCLRGamepadFamily NCLRGamepadFamilyForController(GCController *controller) {
    NSString *category = controller.productCategory;
    NSString *name = controller.vendorName;
    if ([category isEqualToString:GCProductCategoryDualSense] ||
        [name localizedCaseInsensitiveContainsString:@"DualSense"]) {
        return NCLRGamepadPlayStation;
    }
    if ([category isEqualToString:GCProductCategoryDualShock4] ||
        [name localizedCaseInsensitiveContainsString:@"DualShock 4"]) {
        return NCLRGamepadDualShock4;
    }
    if ([name localizedCaseInsensitiveContainsString:@"DualShock 3"] ||
        [name localizedCaseInsensitiveContainsString:@"PLAYSTATION(R)3"]) {
        return NCLRGamepadDualShock3;
    }
    if ([name localizedCaseInsensitiveContainsString:@"Steam"]) return NCLRGamepadSteam;
    // Apple names the controls by position. The original symbol exposes the
    // Nintendo labels without depending on a localized controller name.
    GCExtendedGamepad *extended = controller.extendedGamepad;
    if ([extended.buttonB.unmappedSfSymbolsName hasPrefix:@"a.circle"] ||
        [category localizedCaseInsensitiveContainsString:@"Nintendo"] ||
        [category localizedCaseInsensitiveContainsString:@"Switch"] ||
        [category localizedCaseInsensitiveContainsString:@"Joy-Con"]) {
        return NCLRGamepadNintendo;
    }
    if ([category isEqualToString:GCProductCategoryXboxOne] ||
        [name localizedCaseInsensitiveContainsString:@"Xbox"] ||
        [extended.buttonA.unmappedSfSymbolsName hasPrefix:@"a.circle"]) {
        return NCLRGamepadXbox;
    }
    return NCLRGamepadGeneric;
}

static uint32_t NCLRGamepadDirectionMask(GCControllerDirectionPad *dpad) {
    uint32_t buttons = 0;
    if (dpad.up.isPressed) buttons |= NCLRGamepadUp;
    if (dpad.down.isPressed) buttons |= NCLRGamepadDown;
    if (dpad.left.isPressed) buttons |= NCLRGamepadLeft;
    if (dpad.right.isPressed) buttons |= NCLRGamepadRight;
    return buttons;
}

static uint32_t NCLRGamepadButtonMask(void) {
    switch (NCLRGamepadKind) {
        case NCLRGamepadProfileKindExtended: {
            GCExtendedGamepad *pad = NCLRGamepadProfile;
            if (!pad) return 0;
            uint32_t buttons = NCLRGamepadDirectionMask(pad.dpad);
            if (pad.buttonA.isPressed) buttons |= NCLRGamepadSouth;
            if (pad.buttonB.isPressed) buttons |= NCLRGamepadEast;
            if (pad.buttonX.isPressed) buttons |= NCLRGamepadWest;
            if (pad.buttonY.isPressed) buttons |= NCLRGamepadNorth;
            if (pad.leftShoulder.isPressed) buttons |= NCLRGamepadLeftBumper;
            if (pad.rightShoulder.isPressed) buttons |= NCLRGamepadRightBumper;
            if (pad.buttonOptions.isPressed) buttons |= NCLRGamepadSelect;
            if (pad.buttonMenu.isPressed) buttons |= NCLRGamepadStart;
            if (pad.leftThumbstickButton.isPressed) buttons |= NCLRGamepadLeftStick;
            if (pad.rightThumbstickButton.isPressed) buttons |= NCLRGamepadRightStick;
            return buttons;
        }
        case NCLRGamepadProfileKindLegacy: {
            GCGamepad *pad = NCLRLegacyGamepadProfile;
            if (!pad) return 0;
            uint32_t buttons = NCLRGamepadDirectionMask(pad.dpad);
            if (pad.buttonA.isPressed) buttons |= NCLRGamepadSouth;
            if (pad.buttonB.isPressed) buttons |= NCLRGamepadEast;
            if (pad.buttonX.isPressed) buttons |= NCLRGamepadWest;
            if (pad.buttonY.isPressed) buttons |= NCLRGamepadNorth;
            if (pad.leftShoulder.isPressed) buttons |= NCLRGamepadLeftBumper;
            if (pad.rightShoulder.isPressed) buttons |= NCLRGamepadRightBumper;
            return buttons;
        }
        case NCLRGamepadProfileKindMicro: {
            GCMicroGamepad *pad = NCLRMicroGamepadProfile;
            if (!pad) return 0;
            uint32_t buttons = 0;
            if (pad.buttonA.isPressed) buttons |= NCLRGamepadSouth;
            if (pad.buttonX.isPressed) buttons |= NCLRGamepadWest;
            if (pad.buttonMenu.isPressed) buttons |= NCLRGamepadStart;
            return buttons;
        }
        default:
            return 0;
    }
}

static void NCLRSampleGamepad(void) {
    if (NCLRGamepadKind == NCLRGamepadProfileKindNone || !NCLRGamepadController ||
        NCLRGamepadSuspended) return;
    float leftX = 0.0f, leftY = 0.0f, rightX = 0.0f, rightY = 0.0f;
    float leftTrigger = 0.0f, rightTrigger = 0.0f;
    if (NCLRGamepadKind == NCLRGamepadProfileKindExtended && NCLRGamepadProfile) {
        GCExtendedGamepad *pad = NCLRGamepadProfile;
        leftX = pad.leftThumbstick.xAxis.value;
        leftY = pad.leftThumbstick.yAxis.value;
        rightX = pad.rightThumbstick.xAxis.value;
        rightY = pad.rightThumbstick.yAxis.value;
        leftTrigger = pad.leftTrigger.value;
        rightTrigger = pad.rightTrigger.value;
    } else if (NCLRGamepadKind == NCLRGamepadProfileKindMicro && NCLRMicroGamepadProfile) {
        // The micro profile's touch surface is an analog D-pad. Feed it as the
        // left stick so movement and menu navigation work as with a thumbstick.
        GCMicroGamepad *pad = NCLRMicroGamepadProfile;
        leftX = pad.dpad.xAxis.value;
        leftY = pad.dpad.yAxis.value;
    }
    horizon_ios_gamepad_state(NCLRGamepadButtonMask(),
        leftX, leftY, rightX, rightY, leftTrigger, rightTrigger);
}

static void NCLRClearGamepadProfile(void) {
    NCLRGamepadProfile.valueChangedHandler = nil;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    NCLRLegacyGamepadProfile.valueChangedHandler = nil;
#pragma clang diagnostic pop
    NCLRMicroGamepadProfile.valueChangedHandler = nil;
    NCLRGamepadProfile = nil;
    NCLRLegacyGamepadProfile = nil;
    NCLRMicroGamepadProfile = nil;
    NCLRGamepadController = nil;
    NCLRGamepadKind = NCLRGamepadProfileKindNone;
}

/// Drop the pad: forget its profile, tell the engine there is none and take
/// away any pulse nobody can play. A pulse queued before a background pause or
/// an unplug must not come out of whichever pad shows up next.
static void NCLRDetachGamepad(void) {
    (void)horizon_ios_take_rumble();
    NCLRGamepadGeneration += 1;
    NCLRClearGamepadProfile();
    NCLRGamepadMissTicks = 0;
    horizon_ios_gamepad_device(NCLRGamepadNone);
    [NCLRPadHaptics stop];
}

static void NCLRStopGamepad(void) {
    NCLRGamepadSuspended = YES;
    [NCLRGameContacts removeAllObjects];
    horizon_ios_set_touches_idle(0);
    NCLRDetachGamepad();
}

/// The pad the game should read now, or nil. Horizon PE reads the controller
/// the player is actually using (GCController.current). Extended profiles
/// retain priority, then legacy and micro profiles provide a fallback instead
/// of leaving a recognised controller completely unresponsive.
static GCController *NCLRPreferredGamepad(void) {
    NSArray<GCController *> *controllers = GCController.controllers;
    GCController *active = nil;
    if (@available(iOS 14.0, *)) {
        active = GCController.current;
    }
    if (active.extendedGamepad && [controllers containsObject:active]) return active;
    GCController *held = NCLRGamepadController;
    if (held.extendedGamepad && [controllers containsObject:held]) return held;
    for (GCController *candidate in controllers) {
        if (candidate.extendedGamepad) return candidate;
    }
    if (active && [controllers containsObject:active] &&
        NCLRGamepadKindForController(active) != NCLRGamepadProfileKindNone) return active;
    if (held && [controllers containsObject:held] &&
        NCLRGamepadKindForController(held) != NCLRGamepadProfileKindNone) return held;
    for (GCController *candidate in controllers) {
        if (NCLRGamepadKindForController(candidate) != NCLRGamepadProfileKindNone) return candidate;
    }
    return nil;
}

static BOOL NCLRGamepadHasHandler(void) {
    switch (NCLRGamepadKind) {
        case NCLRGamepadProfileKindExtended: return NCLRGamepadProfile.valueChangedHandler != nil;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        case NCLRGamepadProfileKindLegacy: return NCLRLegacyGamepadProfile.valueChangedHandler != nil;
#pragma clang diagnostic pop
        case NCLRGamepadProfileKindMicro: return NCLRMicroGamepadProfile.valueChangedHandler != nil;
        default: return NO;
    }
}

static void NCLRInstallGamepadHandler(GCController *controller) {
    controller.handlerQueue = dispatch_get_main_queue();
    switch (NCLRGamepadKind) {
        case NCLRGamepadProfileKindExtended:
            NCLRGamepadProfile.valueChangedHandler = ^(GCExtendedGamepad *pad, GCControllerElement *element) {
                (void)pad;
                (void)element;
                NCLRSampleGamepad();
            };
            break;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        case NCLRGamepadProfileKindLegacy:
            NCLRLegacyGamepadProfile.valueChangedHandler = ^(GCGamepad *pad, GCControllerElement *element) {
                (void)pad;
                (void)element;
                NCLRSampleGamepad();
            };
            break;
#pragma clang diagnostic pop
        case NCLRGamepadProfileKindMicro:
            NCLRMicroGamepadProfile.valueChangedHandler = ^(GCMicroGamepad *pad, GCControllerElement *element) {
                (void)pad;
                (void)element;
                NCLRSampleGamepad();
            };
            break;
        default:
            break;
    }
}

static void NCLRRefreshGamepad(void) {
    if (NCLRGamepadSuspended ||
        UIApplication.sharedApplication.applicationState != UIApplicationStateActive) return;

    GCController *controller = NCLRPreferredGamepad();
    NSInteger listed = (NSInteger)GCController.controllers.count;
    if (listed != NCLRGamepadListedCount) {
        NCLRGamepadListedCount = listed;
        GCController *current = nil;
        if (@available(iOS 14.0, *)) current = GCController.current;
        NCLRLog(@"gamepad: controllers=%ld current=%@ chosen=%@", (long)listed,
                current.vendorName ?: @"nil", controller.vendorName ?: @"nil");
    }
    if (listed == 0) {
        NSTimeInterval now = CFAbsoluteTimeGetCurrent();
        if (now - NCLRGamepadLastDiscovery >= 3.0) {
            NCLRGamepadLastDiscovery = now;
            [GCController startWirelessControllerDiscoveryWithCompletionHandler:nil];
        }
    }
    if (!controller) {
        // GameController can lose a Bluetooth pad for a moment while it rekeys.
        // Keep the last pad through that, but never keep one that has actually
        // disconnected: its handlers see nothing and the engine is not sampled.
        if (NCLRGamepadKind == NCLRGamepadProfileKindNone) return;
        BOOL gone = !NCLRGamepadController ||
            ![GCController.controllers containsObject:NCLRGamepadController];
        NCLRGamepadMissTicks = gone ? 3 : NCLRGamepadMissTicks + 1;
        if (NCLRGamepadMissTicks >= 3) {
            NCLRLog(@"gamepad: no controller, the pad is released");
            NCLRDetachGamepad();
        }
        return;
    }
    NCLRGamepadMissTicks = 0;
    NCLRGamepadProfileKind kind = NCLRGamepadKindForController(controller);
    BOOL changed = NCLRGamepadController != controller || NCLRGamepadKind != kind;
    if (changed) {
        // A new pad, or the same one chosen again after a detach: its haptic
        // engine belongs to the old selection and cannot be reused.
        NCLRGamepadGeneration += 1;
        [NCLRPadHaptics stop];
        NCLRClearGamepadProfile();
        NCLRGamepadController = controller;
        NCLRGamepadKind = kind;
        if (kind == NCLRGamepadProfileKindExtended) NCLRGamepadProfile = controller.extendedGamepad;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        if (kind == NCLRGamepadProfileKindLegacy) NCLRLegacyGamepadProfile = controller.gamepad;
#pragma clang diagnostic pop
        if (kind == NCLRGamepadProfileKindMicro) NCLRMicroGamepadProfile = controller.microGamepad;
        horizon_ios_gamepad_device(NCLRGamepadFamilyForController(controller));
        NSString *kindName = kind == NCLRGamepadProfileKindExtended ? @"extended" :
            kind == NCLRGamepadProfileKindLegacy ? @"legacy" : @"micro";
        NCLRLog(@"gamepad: %@ (%@), profile %@", controller.vendorName ?: @"Controller",
                controller.productCategory, kindName);
    }
    if (changed || !NCLRGamepadHasHandler()) {
        NCLRInstallGamepadHandler(controller);
    }
    NCLRSampleGamepad();
}

/// GameController posts this when the system makes another pad current (the
/// player picked one up): re-read the pad at once instead of waiting for the
/// watchdog. The notification exists from iOS 14, so the registration is
/// guarded; older systems keep the polling path only.
static void NCLRObserveGamepadCurrent(id target) {
    if (@available(iOS 14.0, *)) {
        [NSNotificationCenter.defaultCenter addObserver:target
                                              selector:@selector(gamepadBecameCurrent:)
                                                  name:GCControllerDidBecomeCurrentNotification
                                                object:nil];
    }
}

@interface NCLRHardwareInput : NSObject {
@protected
    BOOL _leftDown;
    BOOL _rightDown;
    BOOL _middleDown;
    BOOL _leftLockout;
    BOOL _rightLockout;
    BOOL _middleLockout;
}
@property (nonatomic, strong) GCKeyboard *keyboard;
@property (nonatomic, strong) GCMouse *mouse;
@property (nonatomic, strong) GCMouse *notifiedMouse;
@property (nonatomic, weak) GCMouse *disconnectedMouse;
@property (nonatomic, copy) NSArray *mouseObservers;
@property (nonatomic, strong) NSMutableSet<NSNumber *> *keysDown;
@property (nonatomic, strong) NSNumber *repeatKey;
@property (nonatomic, strong) NSTimer *keyRepeatTimer;
@property (nonatomic, assign) CFTimeInterval nextKeyRepeat;
@property (nonatomic, assign) BOOL capsLock;
@property (nonatomic, assign) BOOL running;
@property (nonatomic, strong) NSTimer *watchdog;
@property (nonatomic, assign) NSInteger keyboardMissTicks;
@property (nonatomic, assign) NSInteger mouseMissTicks;
@property (nonatomic, assign) BOOL cursorReady;
@property (nonatomic, assign) CGPoint cursor;
@property (nonatomic, assign) BOOL phoneMouseCaptured;
@property (nonatomic, assign) BOOL loggedSuppressedPhoneTouch;
@property (nonatomic, assign) BOOL loggedPhoneMouseButton;
@property (nonatomic, assign) BOOL loggedPhoneGameClick;
@property (nonatomic) CFTimeInterval lastPhoneMouseButton;
@property (nonatomic) CFTimeInterval phoneMouseResumeAt;
@property (nonatomic, strong) NSHashTable<UITouch *> *phoneMouseContacts;
@property (nonatomic, strong) NSHashTable<UITouch *> *phoneFingerContacts;
@property (nonatomic, strong) UITouch *phoneUIKitButtonContact;
@property (nonatomic) UIEventButtonMask phoneUIKitButtons;
@property (nonatomic) UIEventButtonMask phoneRawButtonsSeen;
@property (nonatomic, weak) UIWindow *cursorWindow;
@property (nonatomic, weak) UIWindow *gamePointerWindow;
@property (nonatomic, weak) UIViewController<NCLRGamePointerLock> *pointerLockController;
@property (nonatomic, assign) BOOL mouseLook;
@property (nonatomic, assign) BOOL mouseInputActive;
@property (nonatomic, assign) BOOL virtualCursorVisible;
@property (nonatomic, assign) BOOL imeActive;
@property (nonatomic, assign) BOOL lockDesired;
@property (nonatomic, assign) BOOL lockHeld;
@property (nonatomic, assign) BOOL leftDown;
@property (nonatomic, assign) BOOL rightDown;
@property (nonatomic, assign) BOOL middleDown;
@property (nonatomic, assign) BOOL leftLockout;
@property (nonatomic, assign) BOOL rightLockout;
@property (nonatomic, assign) BOOL middleLockout;
@property (nonatomic, strong) NSTimer *buttonWatch;
@property (nonatomic, strong) NSTimer *mouseWatch;
/// Plays the engine's pending touch-control tick once per frame; nil when the
/// player turned touch haptics off.
@property (nonatomic, strong) NSTimer *hapticWatch;
@property (nonatomic, assign) BOOL touchHapticsEnabled;
/// The iOS 17/18 window-level touch bridge, when it is installed.
@property (nonatomic, strong) NCLRTouchForwarder *touchForwarder;
@property (nonatomic, weak) UIWindow *touchForwarderWindow;
@property (nonatomic, assign) BOOL touchBridgeLogged;
/// The transparent overlay window the bridge lives on, one level above the
/// game window: on iOS 17/18 even a window-level recognizer on the game window
/// itself receives no touches.
@property (nonatomic, strong) UIWindow *touchOverlayWindow;
+ (instancetype)shared;
- (void)startMouseObservation;
- (void)refreshMouseDevice;
- (NSString *)mouseDiagnostics;
- (void)start;
- (void)stop;
- (void)applyMotionDX:(float)deltaX dy:(float)deltaY;
- (void)handleHardwareMouseButton:(int)button pressed:(BOOL)pressed;
- (void)handlePointerEvent:(UIEvent *)event;
- (BOOL)consumePhoneMouseTouchEvent:(UIEvent *)event;
- (void)beginPhoneMouseCapture;
- (void)endPhoneMouseCapture;
- (BOOL)phoneUIKitButtonIsDown:(int)button;
- (BOOL)usesHardwareButtons;
- (void)publishMenuCursorInView:(UIView *)view;
- (void)setButton:(int)button down:(BOOL)down;
- (void)reconcileButtons;
- (void)reconcileButton:(int)button pressed:(BOOL)pressed lockout:(BOOL *)lockout;
- (void)releaseAllButtons;
- (void)refreshPointerLock;
- (void)publishHardwareInput;
- (void)requestPointerLock;
- (void)ensureTouchBridge;
- (void)ensureTouchBridgeOnWindow:(UIWindow *)window;
- (void)removeTouchBridge;
- (void)setTouchOverlayEnabled:(BOOL)enabled;
- (UIWindow *)keyWindowForPointer;
/// The phone's own tick under a touch control, as Horizon PE gives it: the
/// engine records the style, and this reads it each frame and plays it.
- (void)startTouchHaptics;
- (void)stopTouchHaptics;
- (void)hapticWatchTick:(NSTimer *)timer;
/// GameController reports key edges only, so a held text or navigation key
/// needs its own repeat: this starts one for `code`, and stops whichever was
/// running. Both are no-ops once the key has been released.
- (void)beginKeyRepeat:(NSNumber *)code;
- (void)stopKeyRepeat;
- (void)startMouseWatch;
- (void)stopMouseWatch;
- (void)mouseWatchTick:(NSTimer *)timer;
- (void)releaseHardwareKeysAfterKeyboardDisconnect;
@end

// iPhone <=18 uses the input behavior shipped in build 202612060447.
// Its event, lifecycle, coordinate and button methods are isolated here.
@interface NCLRLegacyPhoneInput : NCLRHardwareInput
@property (nonatomic) BOOL legacyMenuUsesRelativeMotion;
@property (nonatomic) BOOL legacyMenuReceivedHover;
@property (nonatomic) UIEventButtonMask directMouseButtons;
@end

// Keep the preference intact across hot-plug. Use the same debounced device
// as the engine, including during a brief Bluetooth rekey.
static BOOL NCLRVirtualMouseActive(void) {
    return NCLRVirtualMouseMode && NCLRHardwareInput.shared.mouse == nil;
}

@implementation NCLRHardwareInput
+ (instancetype)shared {
    static NCLRHardwareInput *input;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        Class inputClass = NCLRCurrentInputRoute() == NCLRInputRouteLegacyPhone
            ? NCLRLegacyPhoneInput.class : NCLRHardwareInput.class;
        input = [[inputClass alloc] init];
    });
    return input;
}

- (instancetype)init {
    self = [super init];
    if (self) {
        _keysDown = [NSMutableSet set];
        _phoneMouseContacts = [NSHashTable weakObjectsHashTable];
        _phoneFingerContacts = [NSHashTable weakObjectsHashTable];
    }
    return self;
}

- (void)startMouseObservation {
    if (self.mouseObservers) return;
    NSMutableArray *observers = [NSMutableArray array];
    __weak typeof(self) weakSelf = self;
    for (NSNotificationName name in @[GCMouseDidConnectNotification, GCMouseDidBecomeCurrentNotification,
                                      GCMouseDidDisconnectNotification, UIApplicationDidBecomeActiveNotification]) {
        id token = [NSNotificationCenter.defaultCenter addObserverForName:name object:nil
            queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) {
            NCLRHardwareInput *input = weakSelf;
            GCMouse *device = [note.object isKindOfClass:GCMouse.class] ? note.object : nil;
            if (device && [note.name isEqualToString:GCMouseDidDisconnectNotification]) {
                input.disconnectedMouse = device;
                if (input.notifiedMouse == device) input.notifiedMouse = nil;
                if (input.mouse == device) [input detachMouse];
            } else if (device) {
                input.notifiedMouse = device;
                if (input.disconnectedMouse == device) input.disconnectedMouse = nil;
            }
            if (input.running) [input refreshDevices];
            else [input refreshMouseDevice];
        }];
        [observers addObject:token];
    }
    self.mouseObservers = observers;
    [self refreshMouseDevice];
}

- (void)refreshMouseDevice {
    GCMouse *mouse = GCMouse.current;
    if (mouse == self.disconnectedMouse) mouse = nil;
    if (!mouse) mouse = self.notifiedMouse;
    if (!mouse) {
        for (GCMouse *listed in GCMouse.mice) {
            if (listed != self.disconnectedMouse) {
                mouse = listed;
                break;
            }
        }
    }
    self.mouseMissTicks = mouse ? 0 : self.mouseMissTicks + 1;
    GCMouse *wanted = mouse ?: (self.mouseMissTicks >= 3 ? nil : self.mouse);
    if (wanted == self.mouse) return;
    [self detachMouse];
    self.mouse = wanted;
    [self attachMouse:wanted];
    NCLRLog(@"input: mouse bound=%d profile=%d notification=%d", wanted != nil, wanted.mouseInput != nil,
            wanted != nil && wanted == self.notifiedMouse);
}

- (NSString *)mouseDiagnostics {
    NSString *status = self.mouse.mouseInput.mouseMovedHandler ? @"已绑定" :
        (self.mouse ? @"已发现，等待输入接口" : @"未发现设备");
    NSString *routes[] = {@"iPhone 旧版", @"iPhone UIKit", @"iPadOS", @"默认"};
    return [NSString stringWithFormat:@"输入路径 %@\nGameController %@ · 辅助触控 %@",
            routes[NCLRCurrentInputRoute()], status, UIAccessibilityIsAssistiveTouchRunning() ? @"开" : @"关"];
}

- (void)start {
    if (self.running) return;
    [self startMouseObservation];
    self.running = YES;
    NCLRGamepadSuspended = NO;
    self.loggedPhoneGameClick = NO;
    self.lastPhoneMouseButton = 0;
    self.phoneMouseResumeAt = 0;
    self.cursorWindow = nil;
    self.cursorReady = NO;
    [self.phoneMouseContacts removeAllObjects];
    [self.phoneFingerContacts removeAllObjects];
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:GCKeyboardDidConnectNotification object:nil];
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:GCKeyboardDidDisconnectNotification object:nil];
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:GCControllerDidConnectNotification object:nil];
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:GCControllerDidDisconnectNotification object:nil];
    NCLRObserveGamepadCurrent(self);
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
    [center addObserver:self selector:@selector(windowResignedKey:)
                   name:UIWindowDidResignKeyNotification object:nil];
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
    [self startMouseWatch];
    [self refreshDevices];
    [NCLRVirtualMouse.shared start];
}

- (void)stop {
    if (!self.running) return;
    self.running = NO;
    [self.watchdog invalidate];
    self.watchdog = nil;
    [self.buttonWatch invalidate];
    self.buttonWatch = nil;
    [self stopMouseWatch];
    [self stopTouchHaptics];
    [NSNotificationCenter.defaultCenter removeObserver:self];
    [self removeTouchBridge];
    [NCLRVirtualMouse.shared stop];
    [self detachKeyboard:YES];
    NCLRStopGamepad();
    [self refreshPointerLock];
    self.imeActive = NO;
    horizon_ios_set_hardware_input(0, 0, 0);
    self.cursorReady = NO;
}

/// The system made another pad current: read it now rather than at the next
/// watchdog tick, so the pad the player just picked up takes over at once.
- (void)gamepadBecameCurrent:(NSNotification *)note {
    (void)note;
    NCLRRunOnMain(^{ NCLRRefreshGamepad(); });
}

- (void)devicesChanged:(NSNotification *)note {
    if ([note.name isEqualToString:UIApplicationWillResignActiveNotification] ||
        [note.name isEqualToString:UIApplicationDidEnterBackgroundNotification]) {
        // Leaving the app is another place a release never arrives; the game
        // must not keep mining behind the launcher.
        [self.touchForwarder cancelActiveTouches];
        // A held key's repeat must go with the key itself: the keys are released
        // below, and the timer would otherwise fire once before it noticed.
        [self stopKeyRepeat];
        [self releaseAllButtons];
        horizon_ios_release_hardware_keys();
        [self.keysDown removeAllObjects];
        NCLRStopGamepad();
    } else if ([note.name isEqualToString:GCKeyboardDidDisconnectNotification]) {
        // UIKit owns key events now. A Bluetooth keyboard can drop briefly
        // while it rekeys; delay the release so a held key is not lost on a
        // transient reconnect.
        [self releaseHardwareKeysAfterKeyboardDisconnect];
    } else if ([note.name isEqualToString:UIApplicationDidBecomeActiveNotification]) {
        NCLRGamepadSuspended = NO;
    }
    __weak typeof(self) weakSelf = self;
    NCLRRunOnMain(^{ [weakSelf refreshDevices]; });
}

- (void)watchdogTick:(NSTimer *)timer {
    (void)timer;
    [self refreshDevices];
}

- (void)publishHardwareInput {
    BOOL hasKeyboard = self.keyboard != nil;
    BOOL hasMouse = self.mouse != nil;
    BOOL phone = UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPhone;
    BOOL pad = NCLRCurrentInputRoute() == NCLRInputRoutePad;
    // On iPad the game draws the pointer only while its UIKit pointer lock is
    // actually held. If the lock is pending or lost, keep UIKit's pointer as
    // the fallback so a second, game-owned cursor cannot appear.
    BOOL ownPointer = phone || (pad && self.lockHeld);
    horizon_ios_set_hardware_input((hasKeyboard || hasMouse) ? 1 : 0, hasMouse ? 1 : 0,
                                   ownPointer ? 1 : 0);
}

- (void)refreshDevices {
    if (!self.running) return;
    NCLRRestoreVisibleKeyWindow();
    [self ensureTouchBridge];
    GCKeyboard *keyboard = GCKeyboard.coalescedKeyboard;
    self.keyboardMissTicks = keyboard ? 0 : self.keyboardMissTicks + 1;
    // A Bluetooth device can briefly drop off GameController while it rekeys.
    // Keep the last device and its handlers for a few watchdog ticks so a
    // transient miss does not flap the touch controls or the mouse capture.
    GCKeyboard *wantedKeyboard = keyboard ?: (self.keyboardMissTicks >= 3 ? nil : self.keyboard);
    if (wantedKeyboard != self.keyboard) {
        [self detachKeyboard:YES];
        self.keyboard = wantedKeyboard;
        [self attachKeyboard:wantedKeyboard];
    }
    [self refreshMouseDevice];
    if (self.mouse) [self startMouseWatch];
    else [self stopMouseWatch];
    NCLRRefreshGamepad();
    BOOL hasKeyboard = self.keyboard != nil;
    BOOL hasMouse = self.mouse != nil;
    [self publishHardwareInput];
    [NCLRVirtualMouse.shared attach];
    [NCLRMenuWheel.shared refresh];
    horizon_ios_set_keyboard_connected(hasKeyboard ? 1 : 0);
    // With no GCMouse, AssistiveTouch or an iPad trackpad is the pointer: its
    // UIKit contacts become the mouse. With one attached, GameController sends it.
    horizon_ios_set_indirect_pointer_as_mouse(hasMouse ? 0 : 1);
    [self refreshPointerLock];
    [self reconcileButtons];
}

- (UIWindow *)keyWindowForPointer {
    UIWindow *fallback = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *candidate in ((UIWindowScene *)scene).windows) {
            if (candidate.hidden || candidate.alpha < 0.01 || !candidate.userInteractionEnabled) continue;
            if (candidate.isKeyWindow) return candidate;
        if (!fallback && candidate.canBecomeKeyWindow) fallback = candidate;
        }
    }
    return fallback;
}

- (void)removeTouchBridge {
    [self setTouchOverlayEnabled:NO];
    self.touchForwarder = nil;
    self.touchForwarderWindow = nil;
    self.touchOverlayWindow = nil;
}

- (void)setTouchOverlayEnabled:(BOOL)enabled {
    if (!enabled) [self.touchForwarder cancelActiveTouches];
    self.touchOverlayWindow.hidden = !enabled || self.touchForwarder == nil;
}

/// Installs the bridge on one window: both the key-window notification (with
/// the window UIKit just named) and the watchdog (whatever the scene list
/// reports) use it, so a window created a moment ago does not depend on the
/// scene list catching up.
- (void)ensureTouchBridgeOnWindow:(UIWindow *)window {
    if (!NCLRHardwareGameActive || !NCLRNeedsTouchBridge()) return;
    if (!window || window.hidden || window.alpha < 0.01) {
        static BOOL logged;
        if (!logged && self.running) {
            logged = YES;
            NCLRLog(@"touch bridge: no visible window yet");
        }
        return;
    }
    if ([window.rootViewController isKindOfClass:UIAlertController.class]) return;
    // The launcher has its own UIWindow; only winit's game window
    // (WinitUIWindow) needs the bridge. Installing it on the launcher window
    // made "start game" and every toggle/button dead, because the recognizer
    // cancelled the launcher's taps.
    if (![NSStringFromClass(window.class) containsString:@"Winit"]) return;
    UIView *game = window.rootViewController.view;
    UIWindowScene *scene = window.windowScene;
    if (!game || !scene) return;
    if (self.touchForwarderWindow == window && self.touchForwarder.gameView == game) {
        return;
    }

    // Some iOS versions never deliver fingers to the winit window. Receive
    // them in a plain UIKit window and convert to the game view's coordinates.
    [self removeTouchBridge];
    UIWindow *overlay = [[NCLRTouchOverlayWindow alloc] initWithWindowScene:scene];
    overlay.windowLevel = UIWindowLevelNormal + 1;
    overlay.backgroundColor = UIColor.clearColor;
    UIViewController *root = [NCLRTouchOverlayController new];
    NCLRTouchForwarder *forwarder = [[NCLRTouchForwarder alloc] initWithFrame:window.bounds];
    forwarder.gameView = game;
    forwarder.mouseContacts = self.phoneMouseContacts;
    forwarder.sharedMouseContacts = self.phoneMouseContacts;
    root.view = forwarder;
    overlay.rootViewController = root;
    self.touchOverlayWindow = overlay;
    self.touchForwarder = forwarder;
    self.touchForwarderWindow = window;
    window.userInteractionEnabled = YES;
    game.userInteractionEnabled = YES;
    game.multipleTouchEnabled = YES;
    [self setTouchOverlayEnabled:YES];
    // A finger that lands while the game window is still not key must make it
    // key; `horizon_ios_touch` drops the event when winit has no key window.
    if (!window.isKeyWindow) [window makeKeyWindow];
    if (!self.touchBridgeLogged) {
        self.touchBridgeLogged = YES;
        NCLRLog(@"touch bridge: iOS %ld legacy=%d target=%@(overlay) viewClass=%@ key=%d",
                (long)NSProcessInfo.processInfo.operatingSystemVersion.majorVersion,
                NCLRLegacyTouchDispatch(),
                NSStringFromClass(overlay.class),
                NSStringFromClass(game.class), window.isKeyWindow);
    }
}

- (void)ensureTouchBridge {
    [self ensureTouchBridgeOnWindow:[self keyWindowForPointer]];
}

- (void)pointerLockStateChanged:(NSNotification *)note {
    (void)note;
    // The system drops the lock by itself (its own release gesture, a scene
    // that stops qualifying). Re-derive what we hide and heal any button the
    // path change swallowed; the next click asks for the lock again.
    [self refreshPointerLock];
}

- (void)windowBecameKey:(NSNotification *)note {
    [self ensureTouchBridgeOnWindow:note.object];
    [self refreshPointerLock];
}

- (void)windowResignedKey:(NSNotification *)note {
    if (note.object == self.gamePointerWindow) [self refreshPointerLock];
}

- (void)startMouseWatch {
    // Only a bound GCMouse needs the recovery heartbeat.
    if (self.mouseWatch || !self.mouse) return;
    // GameController callbacks are the primary path. This heartbeat samples
    // buttons independently of rendering and refreshes handlers that quietly
    // stopped firing, so a dropped callback cannot strand a click or movement.
    self.mouseWatch = [NSTimer timerWithTimeInterval:1.0 / 120.0
                                              target:self
                                            selector:@selector(mouseWatchTick:)
                                            userInfo:nil
                                             repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:self.mouseWatch forMode:NSRunLoopCommonModes];
}

- (void)stopMouseWatch {
    [self.mouseWatch invalidate];
    self.mouseWatch = nil;
}

- (void)mouseWatchTick:(NSTimer *)timer {
    (void)timer;
    horizon_ios_poll_hardware_mouse();
}

- (void)releaseHardwareKeysAfterKeyboardDisconnect {
    // A real disconnect still releases promptly, but a short grace avoids
    // dropping a held movement key while a Bluetooth keyboard rekeys and
    // reconnects.
    __weak typeof(self) weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.5 * NSEC_PER_SEC)),
                   dispatch_get_main_queue(), ^{
        NCLRHardwareInput *strongSelf = weakSelf;
        if (!strongSelf || !strongSelf.running) return;
        if (GCKeyboard.coalescedKeyboard != nil) return;
        horizon_ios_release_hardware_keys();
    });
}

- (void)buttonWatchTick:(NSTimer *)timer {
    (void)timer;
    [self refreshPointerLock];
    [self reconcileButtons];
    if (NCLRGamepadKind != NCLRGamepadProfileKindNone && NCLRHardwareGameActive) {
        // Callbacks capture quick taps. Sample held controls as well in
        // case the system dropped a callback while changing input devices.
        horizon_ios_set_touches_idle(NCLRGameContacts.anyObject == nil);
        NCLRSampleGamepad();
        [NCLRPadHaptics playPendingPulseForController:NCLRGamepadController
                                    generation:NCLRGamepadGeneration];
    } else {
        // No pad can play a pulse now: take it so it cannot fire later on a pad
        // that was not the one it was meant for.
        (void)horizon_ios_take_rumble();
    }
    [NCLRVirtualMouse.shared attach];
}

- (void)startTouchHaptics {
    [self stopTouchHaptics];
    // The keymap may say `touchHaptics: false`; it is read at each game start,
    // like the touch layout itself.
    self.touchHapticsEnabled = NCLRTouchHapticsPreference();
    if (!self.touchHapticsEnabled) return;
    self.hapticWatch = [NSTimer timerWithTimeInterval:1.0 / 60.0
                                               target:self
                                             selector:@selector(hapticWatchTick:)
                                             userInfo:nil
                                              repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:self.hapticWatch forMode:NSRunLoopCommonModes];
}

- (void)stopTouchHaptics {
    [self.hapticWatch invalidate];
    self.hapticWatch = nil;
    // A tick nobody will play must not fire after the controls are gone.
    (void)horizon_ios_take_touch_haptic();
}

/// One play per frame: a press queues a style and this answers it. The
/// generators are made per tick, as Horizon PE does, so a tick lands at once
/// instead of after a generator has to wake up.
- (void)hapticWatchTick:(NSTimer *)timer {
    (void)timer;
    uint32_t style = horizon_ios_take_touch_haptic();
    if (style == 0) return;
    if (!NCLRHardwareGameActive || self.imeActive ||
        UIApplication.sharedApplication.applicationState != UIApplicationStateActive) return;
    switch (style) {
        case 1:
            [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleMedium]
                impactOccurred];
            break;
        case 2: {
            UISelectionFeedbackGenerator *selection = [[UISelectionFeedbackGenerator alloc] init];
            [selection selectionChanged];
            break;
        }
        case 3:
            [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleRigid]
                impactOccurred];
            break;
        default:
            [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleLight]
                impactOccurred];
            break;
    }
}

- (void)refreshPointerLock {
    UIWindow *window = [self keyWindowForPointer];
    UIWindowScene *scene = window.windowScene;
    BOOL focused = self.running && NCLRHardwareGameActive && ![NCLRMenuRuntime visible] && window.isKeyWindow &&
        [NSStringFromClass(window.class) containsString:@"Winit"] &&
        scene.activationState == UISceneActivationStateForegroundActive &&
        UIApplication.sharedApplication.applicationState == UIApplicationStateActive &&
        !window.rootViewController.presentedViewController;
    UIWindow *gameWindow = focused ? window : nil;
    BOOL active = focused && self.mouse != nil && !self.imeActive;
    BOOL mouseLook = active && horizon_ios_pointer_hidden() != 0;
    BOOL windowChanged = gameWindow != self.gamePointerWindow;
    if (!active || windowChanged) [self endPhoneMouseCapture];
    BOOL phone = NCLRUsesPhoneMouseCapture();
    // Horizon PE: on a phone the pointer is the window's own GCMouse capture
    // (winit's `set_cursor_grab` fallback), not a UIKit pointer lock. Asking
    // the system for a lock here fights that path, so only iPad keeps the
    // shell's pointer-lock protocol.
    BOOL isPhone = UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPhone;
    // Keep the system cursor hidden across game menus. Only winit's capture
    // flag switches GCMouse between camera motion and the drawn menu cursor.
    BOOL pad = NCLRCurrentInputRoute() == NCLRInputRoutePad;
    BOOL desired = pad ? active : (!isPhone && mouseLook);
    UIPointerLockState *systemLock = active ? scene.pointerLockState : nil;
    BOOL held = !phone && systemLock.isLocked;
    BOOL requestChanged = windowChanged || desired != self.lockDesired;
    BOOL inputChanged = windowChanged || mouseLook != self.mouseLook || active != self.mouseInputActive;
    BOOL heldChanged = held != self.lockHeld;

    self.gamePointerWindow = gameWindow;
    self.lockDesired = desired;
    self.lockHeld = held;
    self.mouseLook = mouseLook;
    self.mouseInputActive = active;
    if (heldChanged) [self publishHardwareInput];
    if (gameWindow && gameWindow != self.cursorWindow) {
        self.cursorWindow = gameWindow;
        self.cursorReady = NO;
    }
    BOOL gameCursor = focused && !self.imeActive &&
        (NCLRVirtualMouseActive() || (phone ? self.phoneMouseCaptured : held));
    BOOL cursorChanged = gameCursor != self.virtualCursorVisible;
    self.virtualCursorVisible = gameCursor;
    if (!requestChanged && !heldChanged && !inputChanged && !cursorChanged) return;
    if (inputChanged || !phone) [self releaseAllButtons];
    if (!pad && active && gameCursor && !mouseLook) {
        [self publishMenuCursorInView:gameWindow.rootViewController.view];
    }
    horizon_ios_set_locked_mouse_cursor(gameCursor ? 1 : 0);
    if (requestChanged && !isPhone) [self requestPointerLock];
    NCLRLog(@"pointer: capture=%d request=%d locked=%d look=%d gameCursor=%d available=%d virtual=%d",
            self.phoneMouseCaptured, desired, held, mouseLook, gameCursor,
            systemLock != nil, NCLRVirtualMouseActive());
}

- (void)requestPointerLock {
    UIViewController<NCLRGamePointerLock> *previous = self.pointerLockController;
    UIViewController<NCLRGamePointerLock> *controller =
        (UIViewController<NCLRGamePointerLock> *)self.gamePointerWindow.rootViewController;
    self.pointerLockController = controller;
    NCLRPointerLockWanted = self.lockDesired;
    if (previous != controller) {
        [previous nclrSetPointerLockWanted:NO];
        [previous setNeedsUpdateOfPrefersPointerLocked];
    }
    [controller nclrSetPointerLockWanted:self.lockDesired];
    [controller setNeedsUpdateOfPrefersPointerLocked];
    [self.touchOverlayWindow.rootViewController setNeedsUpdateOfPrefersPointerLocked];
}

- (BOOL)usesHardwareButtons {
    if (!self.mouseInputActive) return NO;
    // Poll for a release to retry a dropped system lock even in menus.
    if (NCLRCurrentInputRoute() == NCLRInputRoutePad) return YES;
    return NCLRUsesPhoneMouseCapture() ? self.phoneMouseCaptured : (self.lockHeld || self.mouseLook);
}

- (BOOL)phoneUIKitButtonIsDown:(int)button {
    UIEventButtonMask mask = UIEventButtonMaskForButtonNumber(button + 1);
    return (self.phoneUIKitButtons & mask) && !(self.phoneRawButtonsSeen & mask);
}

- (void)reconcileButtons {
    if (UIApplication.sharedApplication.applicationState != UIApplicationStateActive) return;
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
    if (![self usesHardwareButtons]) {
        if (!mouse.mouseInput.leftButton.isPressed) self.leftLockout = NO;
        if (!mouse.mouseInput.rightButton.isPressed) self.rightLockout = NO;
        if (!mouse.mouseInput.middleButton.isPressed) self.middleLockout = NO;
        return;
    }
    [self reconcileButton:0 pressed:mouse.mouseInput.leftButton.isPressed || [self phoneUIKitButtonIsDown:0]
                  lockout:&_leftLockout];
    [self reconcileButton:1 pressed:mouse.mouseInput.rightButton.isPressed || [self phoneUIKitButtonIsDown:1]
                  lockout:&_rightLockout];
    [self reconcileButton:2 pressed:mouse.mouseInput.middleButton.isPressed || [self phoneUIKitButtonIsDown:2]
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
    self.phoneUIKitButtons = 0;
    self.phoneUIKitButtonContact = nil;
    GCMouse *mouse = self.mouse;
    if (mouse) {
        BOOL phone = NCLRUsesPhoneMouseCapture();
        self.leftLockout = mouse.mouseInput.leftButton.isPressed && (!phone || self.leftDown || self.leftLockout);
        self.rightLockout = mouse.mouseInput.rightButton.isPressed && (!phone || self.rightDown || self.rightLockout);
        self.middleLockout = mouse.mouseInput.middleButton.isPressed && (!phone || self.middleDown || self.middleLockout);
    }
    [self setButton:0 down:NO];
    [self setButton:1 down:NO];
    [self setButton:2 down:NO];
}

- (void)setButton:(int)button down:(BOOL)down {
    if (down && ([NCLRMenuRuntime visible] || UIApplication.sharedApplication.applicationState != UIApplicationStateActive)) return;
    BOOL *slot = NULL;
    switch (button) {
        case 0: slot = &_leftDown; break;
        case 1: slot = &_rightDown; break;
        case 2: slot = &_middleDown; break;
        default: return;
    }
    if (*slot == down) return;
    *slot = down;
    if (NCLRHardwareGameActive && GCMouse.mice.count == 0 && !NCLRVirtualMouseMode) {
        if (self.phoneMouseCaptured && !self.mouseLook) {
            [self publishMenuCursorInView:self.gamePointerWindow.rootViewController.view];
            if (down && !self.loggedPhoneGameClick) {
                self.loggedPhoneGameClick = YES;
                NCLRLog(@"input: iPhone menu click button=%d at %.1f,%.1f", button, self.cursor.x, self.cursor.y);
            }
        }
        horizon_ios_hardware_mouse_button(button, down ? 1 : 0);
    }
    if (!NCLRUsesPhoneMouseCapture() && !down && self.lockDesired && !self.lockHeld) {
        // A click is the user gesture iPadOS wants before it grants back a lock
        // it dropped, and the field rule is to ask on the release: asking on
        // the press flips the pointer path in the middle of the click and
        // strands its release on the other one.
        [self requestPointerLock];
    }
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
    // Horizon PE: UIKit's UIKey presses on winit's view are the keyboard, so the
    // shell must not install a second owner -- two owners made a key depend on
    // which one arrived first. The body stays for the pointer/IME paths below.
    (void)keyboard;
    return;
    if (!keyboard) return;
    keyboard.handlerQueue = dispatch_get_main_queue();
    __weak typeof(self) weakSelf = self;
    keyboard.keyboardInput.keyChangedHandler =
        ^(GCKeyboardInput *input, GCControllerButtonInput *key, GCKeyCode keyCode, BOOL pressed) {
        (void)key;
        NCLRRunOnMain(^{
            NCLRHardwareInput *strongSelf = weakSelf;
            if (!strongSelf || !NCLRHardwareGameActive ||
                UIApplication.sharedApplication.applicationState != UIApplicationStateActive) return;
            if (keyCode == GCKeyCodeCapsLock && pressed) {
                strongSelf.capsLock = !strongSelf.capsLock;
            }
            uint8_t modifiers = [strongSelf modifiersForInput:input];
            NSNumber *code = @(keyCode);
            BOOL repeat = pressed && [strongSelf.keysDown containsObject:code];
            if (pressed) {
                [strongSelf.keysDown addObject:code];
                // GameController reports button edges. UIKit's presses repeat
                // while held, so reproduce that behavior for text/navigation
                // keys while retaining the existing physical-key transport.
                BOOL repeatable = (keyCode >= 0x04 && keyCode <= 0x38 && keyCode != 0x29) ||
                                  (keyCode >= 0x4A && keyCode <= 0x52) ||
                                  (keyCode >= 0x54 && keyCode <= 0x63);
                if (repeatable && !repeat && !strongSelf.imeActive) {
                    [strongSelf beginKeyRepeat:code];
                }
            } else {
                [strongSelf.keysDown removeObject:code];
                if ([strongSelf.repeatKey isEqual:code]) [strongSelf stopKeyRepeat];
            }
            horizon_ios_hardware_key((uint16_t)keyCode, pressed ? 1 : 0, repeat ? 1 : 0, modifiers);
        });
    };
}

- (void)stopKeyRepeat {
    [self.keyRepeatTimer invalidate];
    self.keyRepeatTimer = nil;
    self.repeatKey = nil;
    self.nextKeyRepeat = 0.0;
}

- (void)beginKeyRepeat:(NSNumber *)code {
    [self stopKeyRepeat];
    self.repeatKey = code;
    self.nextKeyRepeat = CACurrentMediaTime() + 0.4;
    __weak typeof(self) weakSelf = self;
    self.keyRepeatTimer = [NSTimer timerWithTimeInterval:0.05 repeats:YES block:^(NSTimer *timer) {
        NCLRHardwareInput *input = weakSelf;
        if (!input) {
            [timer invalidate];
            return;
        }
        NSNumber *key = input.repeatKey;
        if (!key || !input.keyboard || !input.running || !NCLRHardwareGameActive || input.imeActive ||
            UIApplication.sharedApplication.applicationState != UIApplicationStateActive ||
            ![input.keysDown containsObject:key]) {
            [input stopKeyRepeat];
            return;
        }
        UIWindow *window = [input keyWindowForPointer];
        if (!window.isKeyWindow || ![NSStringFromClass(window.class) containsString:@"Winit"] ||
            window.rootViewController.presentedViewController) {
            [input stopKeyRepeat];
            return;
        }
        CFTimeInterval now = CACurrentMediaTime();
        if (now < input.nextKeyRepeat) return;
        // Do not catch up missed repeats after a busy frame or system pause.
        input.nextKeyRepeat = now + 0.05;
        uint8_t modifiers = [input modifiersForInput:input.keyboard.keyboardInput];
        horizon_ios_hardware_key((uint16_t)key.unsignedIntegerValue, 1, 1, modifiers);
    }];
    [NSRunLoop.mainRunLoop addTimer:self.keyRepeatTimer forMode:NSRunLoopCommonModes];
}

- (void)detachKeyboard:(BOOL)releaseKeys {
    [self stopKeyRepeat];
    // winit's own GCKeyboard handler (port/winit) owns the key blocks now; clearing
    // them here would leave the next key press unread, because winit only installs
    // them for a device it has not seen before.
    self.keyboard = nil;
    if (releaseKeys) {
        // Keyboard input is owned by winit's UIKit view. Its release hook
        // emits the matching key-ups and clears held modifiers, including
        // keys for which UIKit will never send a key-up after a disconnect.
        horizon_ios_release_hardware_keys();
    }
    [self.keysDown removeAllObjects];
    self.capsLock = NO;
}

- (void)handleHardwareMouseButton:(int)button pressed:(BOOL)pressed {
    NCLRRunOnMain(^{
        if (!self.running) return;
        [self refreshPointerLock];
        if (NCLRUsesPhoneMouseCapture()) {
            self.lastPhoneMouseButton = CACurrentMediaTime();
            self.phoneRawButtonsSeen |= UIEventButtonMaskForButtonNumber(button + 1);
        }
        if (pressed && NCLRUsesPhoneMouseCapture() && !self.loggedPhoneMouseButton) {
            self.loggedPhoneMouseButton = YES;
            NCLRLog(@"input: GameController reported iPhone mouse button %d", button);
        }
        if (pressed) [self beginPhoneMouseCapture];
        BOOL *lockout = button == 0 ? &self->_leftLockout : button == 1 ? &self->_rightLockout : &self->_middleLockout;
        if ([self usesHardwareButtons]) {
            [self reconcileButton:button pressed:pressed lockout:lockout];
        } else if (!pressed) {
            *lockout = NO;
        }
    });
}

- (void)attachMouse:(GCMouse *)mouse {
    // Horizon PE: GCMouse motion and buttons reach the game through winit's own
    // handlers, so the shell installs none (see attachKeyboard).
    (void)mouse;
    return;
    if (!mouse) return;
    mouse.handlerQueue = dispatch_get_main_queue();
    __weak GCMouse *boundMouse = mouse;
    mouse.mouseInput.mouseMovedHandler = ^(GCMouseInput *input, float deltaX, float deltaY) {
        (void)input;
        // GameController calls this on the main queue at the mouse's report
        // rate. Passing each report straight on lets the game's own accumulator
        // feed one turn per frame; batching here added a queue hop and made the
        // view move in steps.
        NCLRHardwareInput *bridge = NCLRHardwareInput.shared;
        if (!boundMouse || bridge.mouse != boundMouse) return;
        if (bridge.running) [bridge applyMotionDX:deltaX dy:deltaY];
    };
    mouse.mouseInput.leftButton.pressedChangedHandler =
        ^(GCControllerButtonInput *button, float value, BOOL pressed) {
        (void)button; (void)value;
        NCLRHardwareInput *bridge = NCLRHardwareInput.shared;
        if (boundMouse && bridge.mouse == boundMouse) [bridge handleHardwareMouseButton:0 pressed:pressed];
    };
    mouse.mouseInput.rightButton.pressedChangedHandler =
        ^(GCControllerButtonInput *button, float value, BOOL pressed) {
        (void)button; (void)value;
        NCLRHardwareInput *bridge = NCLRHardwareInput.shared;
        if (boundMouse && bridge.mouse == boundMouse) [bridge handleHardwareMouseButton:1 pressed:pressed];
    };
    mouse.mouseInput.middleButton.pressedChangedHandler =
        ^(GCControllerButtonInput *button, float value, BOOL pressed) {
        (void)button; (void)value;
        NCLRHardwareInput *bridge = NCLRHardwareInput.shared;
        if (boundMouse && bridge.mouse == boundMouse) [bridge handleHardwareMouseButton:2 pressed:pressed];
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
            NCLRHardwareInput *input = NCLRHardwareInput.shared;
            if (!boundMouse || input.mouse != boundMouse) return;
            if (input.mouseInputActive && input.gamePointerWindow.isKeyWindow) {
                [input beginPhoneMouseCapture];
                if (NCLRUsesPhoneMouseCapture() && !input.phoneMouseCaptured) return;
                horizon_ios_hardware_mouse_scroll(horizontal, vertical);
            }
        });
    };
    if (!NCLRUsesPhoneMouseCapture()) self.cursorReady = NO;
    [self reconcileButtons];
}

- (void)detachMouse {
    // The mouse's blocks belong to winit's GameController handler now; see
    // detachKeyboard.
    self.mouse = nil;
    for (int button = 0; button < 3; button++) {
        [self setButton:button down:NO];
    }
    self.leftLockout = NO;
    self.rightLockout = NO;
    self.middleLockout = NO;
    if (!NCLRUsesPhoneMouseCapture()) self.cursorReady = NO;
    self.loggedPhoneMouseButton = NO;
    self.phoneRawButtonsSeen = 0;
    self.phoneUIKitButtons = 0;
    self.phoneUIKitButtonContact = nil;
    self.lastPhoneMouseButton = 0;
    [self endPhoneMouseCapture];
}

- (void)publishMenuCursorInView:(UIView *)view {
    if (!view || CGRectIsEmpty(view.bounds)) return;
    CGRect bounds = view.bounds;
    CGFloat scale = MAX(1.0, view.contentScaleFactor);
    if (!self.cursorReady) {
        self.cursor = CGPointMake(CGRectGetMidX(bounds), CGRectGetMidY(bounds));
        self.cursorReady = YES;
    }
    self.cursor = CGPointMake(
        MAX(CGRectGetMinX(bounds), MIN(CGRectGetMaxX(bounds) - 1.0 / scale, self.cursor.x)),
        MAX(CGRectGetMinY(bounds), MIN(CGRectGetMaxY(bounds) - 1.0 / scale, self.cursor.y)));
    // While iPad's pointer lock is held the game owns the menu pointer. If
    // the lock is lost, publish UIKit's pointer position instead so clicks
    // still match the system cursor.
    BOOL padFallback = NCLRCurrentInputRoute() == NCLRInputRoutePad &&
        self.mouse != nil && !self.lockHeld;
    if ((GCMouse.mice.count > 0 && !padFallback) || (NCLRVirtualMouseMode && !padFallback)) return;
    horizon_ios_hardware_mouse_position((self.cursor.x - CGRectGetMinX(bounds)) * scale,
                                        (self.cursor.y - CGRectGetMinY(bounds)) * scale);
}

- (void)applyMotionDX:(float)deltaX dy:(float)deltaY {
    if (!self.mouse || !isfinite(deltaX) || !isfinite(deltaY) ||
        (deltaX == 0 && deltaY == 0)) return;
    if (!self.imeActive && (!self.mouseInputActive || (horizon_ios_pointer_hidden() != 0) != self.mouseLook)) {
        [self refreshPointerLock];
    }
    if (!self.mouseInputActive || !self.gamePointerWindow.isKeyWindow) return;
    BOOL resumedPhoneMouse = NCLRUsesPhoneMouseCapture() && !self.phoneMouseCaptured;
    [self beginPhoneMouseCapture];
    if (NCLRUsesPhoneMouseCapture() && !self.phoneMouseCaptured) return;
    if (!self.mouseLook && !self.phoneMouseCaptured && !self.lockHeld) return;
    if (self.mouseLook) {
        double dx = NCLRMouseSwapAxes ? deltaY : deltaX;
        double dy = -(NCLRMouseSwapAxes ? deltaX : deltaY);
        if (NCLRMouseInvertX) dx = -dx;
        if (NCLRMouseInvertY) dy = -dy;
        horizon_ios_hardware_mouse_delta(dx * NCLRMouseSensitivity, dy * NCLRMouseSensitivity);
    } else {
        // An absolute position alone does not notify Horizon that real mouse
        // input resumed after a finger put the engine back in touch mode.
        if (resumedPhoneMouse) horizon_ios_hardware_mouse_delta(deltaX, -(double)deltaY);
        UIView *view = self.gamePointerWindow.rootViewController.view;
        if (!self.cursorReady) [self publishMenuCursorInView:view];
        self.cursor = CGPointMake(self.cursor.x + deltaX, self.cursor.y - deltaY);
        [self publishMenuCursorInView:view];
    }
}

- (void)beginPhoneMouseCapture {
    if (!NCLRUsesPhoneMouseCapture() || self.phoneMouseCaptured || !self.mouseInputActive) return;
    if (self.phoneFingerContacts.count || CACurrentMediaTime() < self.phoneMouseResumeAt) return;
    self.phoneMouseCaptured = YES;
    [self.touchForwarder cancelActiveTouches];
    [NCLRVirtualMouse.shared stop];
    horizon_ios_set_locked_mouse_cursor(1);
    if (!self.mouseLook) [self publishMenuCursorInView:self.gamePointerWindow.rootViewController.view];
    NCLRLog(@"input: iPhone game mouse captured from GameController");
}

- (void)endPhoneMouseCapture {
    if (!self.phoneMouseCaptured) return;
    self.phoneMouseCaptured = NO;
    self.loggedSuppressedPhoneTouch = NO;
    horizon_ios_set_locked_mouse_cursor(0);
    NCLRLog(@"input: iPhone game mouse released");
}

- (BOOL)consumePhoneMouseTouchEvent:(UIEvent *)event {
    if (!NCLRUsesPhoneMouseCapture() || !self.mouse || event.type != UIEventTypeTouches) return NO;
    [self refreshPointerLock];
    if (!self.mouseInputActive || event.allTouches.count == 0) return NO;

    CFTimeInterval now = CACurrentMediaTime();
    GCMouseInput *mouse = self.mouse.mouseInput;
    BOOL physicalButton = mouse.leftButton.isPressed || mouse.rightButton.isPressed || mouse.middleButton.isPressed;
    BOOL recentButton = self.lastPhoneMouseButton > 0 && now - self.lastPhoneMouseButton < 0.06;
    BOOL onlyMouseContacts = YES;
    BOOL fingerBegan = NO;
    BOOL buttonChanged = NO;
    for (UITouch *touch in event.allTouches) {
        UIWindow *window = touch.window ?: touch.view.window;
        if (!window || (window != self.gamePointerWindow && window != self.touchOverlayWindow)) {
            onlyMouseContacts = NO;
            continue;
        }
        BOOL ended = touch.phase == UITouchPhaseEnded || touch.phase == UITouchPhaseCancelled;
        BOOL belongsToMouse = [self.phoneMouseContacts containsObject:touch];
        if (touch.phase == UITouchPhaseBegan) {
            BOOL pointer = touch.type == UITouchTypeIndirectPointer ||
                (touch.type == UITouchTypeDirect && event.buttonMask != 0 && event.allTouches.count == 1);
            BOOL duplicateTap = touch.type == UITouchTypeDirect && event.allTouches.count == 1 &&
                (physicalButton || recentButton || self.phoneUIKitButtons != 0);
            belongsToMouse = pointer || duplicateTap;
            if (belongsToMouse) {
                [self.phoneMouseContacts addObject:touch];
                if (pointer && !self.phoneUIKitButtonContact) {
                    self.phoneUIKitButtonContact = touch;
                    self.phoneUIKitButtons = event.buttonMask ?: UIEventButtonMaskPrimary;
                    buttonChanged = YES;
                }
            } else if (touch.type == UITouchTypeDirect || touch.type == UITouchTypePencil) {
                [self.phoneFingerContacts addObject:touch];
                fingerBegan = YES;
            }
        }
        if (ended) {
            if (touch == self.phoneUIKitButtonContact) {
                self.phoneUIKitButtonContact = nil;
                self.phoneUIKitButtons = 0;
                buttonChanged = YES;
            }
            if ([self.phoneFingerContacts containsObject:touch]) {
                [self.phoneFingerContacts removeObject:touch];
                self.phoneMouseResumeAt = now + 0.20;
            }
        }
        if (!belongsToMouse) onlyMouseContacts = NO;
    }
    if (fingerBegan) {
        self.phoneMouseResumeAt = now + 0.20;
        if (self.phoneMouseCaptured) {
            [self releaseAllButtons];
            [self endPhoneMouseCapture];
            if (NCLRVirtualMouseMode) [NCLRVirtualMouse.shared refresh];
            NCLRLog(@"input: iPhone returned to touch input");
        }
    } else if (buttonChanged || (onlyMouseContacts && physicalButton)) {
        [self beginPhoneMouseCapture];
        [self reconcileButtons];
    }
    if (onlyMouseContacts && !self.loggedSuppressedPhoneTouch) {
        self.loggedSuppressedPhoneTouch = YES;
        NCLRLog(@"input: filtered a UIKit mouse contact from the game touch stream");
    }
    return onlyMouseContacts;
}

- (void)handlePointerEvent:(UIEvent *)event {
    if (!self.mouse || (event.type != UIEventTypeHover && event.type != UIEventTypeTouches)) return;
    if (NCLRVirtualMouseMode && GCMouse.mice.count == 0) return;
    if (NCLRUsesPhoneMouseCapture()) {
        // Some iPhone pointing devices expose button edges on a hover event.
        // Use the mask only; its absolute coordinates belong to UIKit.
        if (event.type == UIEventTypeHover && self.phoneMouseCaptured && !self.phoneUIKitButtonContact &&
            self.phoneUIKitButtons != event.buttonMask &&
            ([event touchesForWindow:self.gamePointerWindow].count ||
             (self.touchOverlayWindow && [event touchesForWindow:self.touchOverlayWindow].count))) {
            self.phoneUIKitButtons = event.buttonMask;
            [self reconcileButtons];
        }
        return;
    }
    [self refreshPointerLock];
    UIWindow *window = self.gamePointerWindow;
    // If a requested iPad lock is still pending or has been lost, UIKit's
    // pointer remains the fallback and its coordinates must keep working.
    if (!self.mouseInputActive || self.lockHeld || self.mouseLook || !window) return;
    UIView *view = window.rootViewController.view;
    if (!view) return;
    NSSet<UITouch *> *touches = [event touchesForWindow:window];
    if (self.touchForwarderWindow == window && !self.touchOverlayWindow.hidden) {
        NSSet<UITouch *> *overlayTouches = [event touchesForWindow:self.touchOverlayWindow];
        if (overlayTouches.count) touches = [touches ?: [NSSet set] setByAddingObjectsFromSet:overlayTouches];
    }
    UITouch *pointer = nil;
    BOOL buttonEdge = NO;
    BOOL contactDown = NO;
    for (UITouch *touch in touches) {
        if (event.type == UIEventTypeHover) {
            if (touch.type != UITouchTypePencil &&
                (touch.phase == UITouchPhaseRegionEntered || touch.phase == UITouchPhaseRegionMoved)) {
                pointer = touch;
            }
            continue;
        }
        if (touch.type != UITouchTypeIndirectPointer) continue;
        switch (touch.phase) {
            case UITouchPhaseBegan:
                buttonEdge = YES;
                contactDown = YES;
                pointer = touch;
                break;
            case UITouchPhaseMoved:
                contactDown = YES;
                pointer = touch;
                break;
            case UITouchPhaseStationary:
                contactDown = YES;
                break;
            case UITouchPhaseEnded:
                buttonEdge = YES;
                if (!pointer) pointer = touch;
                break;
            case UITouchPhaseCancelled:
                buttonEdge = YES;
                break;
            default:
                break;
        }
    }
    if (pointer) {
        UIWindow *source = pointer.window ?: window;
        CGPoint point = [pointer locationInView:source];
        if (source != window) point = [source convertPoint:point toWindow:window];
        self.cursor = [view convertPoint:point fromView:window];
        self.cursorReady = YES;
        [self publishMenuCursorInView:view];
    }
    if (buttonEdge || (pointer && event.type == UIEventTypeHover)) {
        UIEventButtonMask mask = buttonEdge && !contactDown ? 0 : event.buttonMask;
        [self reconcileButton:0 pressed:(mask & UIEventButtonMaskPrimary) != 0 lockout:&_leftLockout];
        [self reconcileButton:1 pressed:(mask & UIEventButtonMaskSecondary) != 0 lockout:&_rightLockout];
        [self reconcileButton:2 pressed:(mask & UIEventButtonMaskForButtonNumber(3)) != 0
                   lockout:&_middleLockout];
    }
}
@end

@implementation NCLRLegacyPhoneInput
// The reference adapter binds devices when the game starts and releases them
// when it stops. Pre-game diagnostics inspect discovery without binding input.
- (void)startMouseObservation {
}

- (NSString *)mouseDiagnostics {
    GCMouse *mouse = self.mouse ?: GCMouse.current ?: GCMouse.mice.firstObject;
    NSString *status = self.mouse.mouseInput.mouseMovedHandler ? @"已绑定" :
        (mouse ? @"已发现，进入游戏后绑定" : @"未发现设备");
    return [NSString stringWithFormat:@"输入路径 iPhone 旧版\nGameController %@ · 辅助触控 %@",
            status, UIAccessibilityIsAssistiveTouchRunning() ? @"开" : @"关"];
}

- (void)start {
    if (self.running) return;
    self.running = YES;
    NCLRGamepadSuspended = NO;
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
                   name:GCControllerDidConnectNotification object:nil];
    [center addObserver:self selector:@selector(devicesChanged:)
                   name:GCControllerDidDisconnectNotification object:nil];
    NCLRObserveGamepadCurrent(self);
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
    [center addObserver:self selector:@selector(windowResignedKey:)
                   name:UIWindowDidResignKeyNotification object:nil];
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
    [self startTouchHaptics];
    [self startMouseWatch];
    [self refreshDevices];
    [NCLRVirtualMouse.shared start];
}

- (void)stop {
    if (!self.running) return;
    self.running = NO;
    [self.watchdog invalidate];
    self.watchdog = nil;
    [self.buttonWatch invalidate];
    self.buttonWatch = nil;
    [self stopMouseWatch];
    [self stopTouchHaptics];
    [NSNotificationCenter.defaultCenter removeObserver:self];
    [self removeTouchBridge];
    [NCLRVirtualMouse.shared stop];
    [self detachKeyboard:YES];
    [self detachMouse];
    NCLRStopGamepad();
    [self refreshPointerLock];
    self.imeActive = NO;
    horizon_ios_set_hardware_input(0, 0, 0);
    self.cursorReady = NO;
}

- (void)devicesChanged:(NSNotification *)note {
    if ([note.name isEqualToString:UIApplicationWillResignActiveNotification] ||
        [note.name isEqualToString:UIApplicationDidEnterBackgroundNotification]) {
        // Leaving the app is another place a release never arrives; the game
        // must not keep mining behind the launcher.
        [self.touchForwarder cancelActiveTouches];
        [self releaseAllButtons];
        horizon_ios_release_hardware_keys();
        [self.keysDown removeAllObjects];
        NCLRStopGamepad();
    } else if ([note.name isEqualToString:GCKeyboardDidDisconnectNotification]) {
        // UIKit owns key events now. A Bluetooth keyboard can drop briefly
        // while it rekeys; delay the release so a held key is not lost on a
        // transient reconnect.
        [self releaseHardwareKeysAfterKeyboardDisconnect];
    } else if ([note.name isEqualToString:UIApplicationDidBecomeActiveNotification]) {
        NCLRGamepadSuspended = NO;
    }
    __weak typeof(self) weakSelf = self;
    NCLRRunOnMain(^{ [weakSelf refreshDevices]; });
}

- (void)refreshDevices {
    if (!self.running) return;
    NCLRRestoreVisibleKeyWindow();
    [self ensureTouchBridge];
    GCKeyboard *keyboard = GCKeyboard.coalescedKeyboard;
    GCMouse *mouse = GCMouse.current;
    if (!mouse) {
        mouse = GCMouse.mice.firstObject;
    }
    self.keyboardMissTicks = keyboard ? 0 : self.keyboardMissTicks + 1;
    self.mouseMissTicks = mouse ? 0 : self.mouseMissTicks + 1;
    // A Bluetooth device can briefly drop off GameController while it rekeys.
    // Keep the last device and its handlers for a few watchdog ticks so a
    // transient miss does not flap the touch controls or the mouse capture.
    GCKeyboard *wantedKeyboard = keyboard ?: (self.keyboardMissTicks >= 3 ? nil : self.keyboard);
    GCMouse *wantedMouse = mouse ?: (self.mouseMissTicks >= 3 ? nil : self.mouse);
    if (wantedKeyboard != self.keyboard) {
        [self detachKeyboard:YES];
        self.keyboard = wantedKeyboard;
        [self attachKeyboard:wantedKeyboard];
    }
    if (wantedMouse != self.mouse) {
        [self detachMouse];
        self.mouse = wantedMouse;
        [self attachMouse:wantedMouse];
    }
    if (self.mouse) [self startMouseWatch];
    else [self stopMouseWatch];
    NCLRRefreshGamepad();
    BOOL hasKeyboard = self.keyboard != nil;
    BOOL hasMouse = self.mouse != nil;
    BOOL ownPointer = UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPhone;
    horizon_ios_set_hardware_input((hasKeyboard || hasMouse) ? 1 : 0, hasMouse ? 1 : 0,
                                   ownPointer ? 1 : 0);
    [NCLRVirtualMouse.shared attach];
    [NCLRMenuWheel.shared refresh];
    // With no GCMouse, AssistiveTouch or an iPad trackpad is the pointer: its
    // UIKit contacts become the mouse. With one attached, GameController sends it.
    horizon_ios_set_indirect_pointer_as_mouse(hasMouse ? 0 : 1);
    [self refreshPointerLock];
    [self reconcileButtons];
}

- (void)setTouchOverlayEnabled:(BOOL)enabled {
    if (!enabled) {
        [self.touchForwarder cancelActiveTouches];
        if (self.touchForwarder.mouseContact) {
            [self releaseAllButtons];
            self.touchForwarder.mouseContact = nil;
        }
    }
    self.touchOverlayWindow.hidden = !enabled || self.touchForwarder == nil;
}

- (void)ensureTouchBridgeOnWindow:(UIWindow *)window {
    if (!NCLRHardwareGameActive || !NCLRNeedsTouchBridge()) return;
    if (!window || window.hidden || window.alpha < 0.01) {
        static BOOL logged;
        if (!logged && self.running) {
            logged = YES;
            NCLRLog(@"touch bridge: no visible window yet");
        }
        return;
    }
    if ([window.rootViewController isKindOfClass:UIAlertController.class]) return;
    // The launcher has its own UIWindow; only winit's game window
    // (WinitUIWindow) needs the bridge. Installing it on the launcher window
    // made "start game" and every toggle/button dead, because the recognizer
    // cancelled the launcher's taps.
    if (![NSStringFromClass(window.class) containsString:@"Winit"]) return;
    UIView *game = window.rootViewController.view;
    UIWindowScene *scene = window.windowScene;
    if (!game || !scene) return;
    BOOL legacyTouch = NCLRLegacyTouchDispatch();
    if (self.touchForwarderWindow == window && self.touchForwarder.gameView == game) {
        if (legacyTouch) self.touchOverlayWindow.frame = [window convertRect:window.bounds toCoordinateSpace:scene.coordinateSpace];
        return;
    }

    // Some iOS versions never deliver fingers to the winit window. Receive
    // them in a plain UIKit window and convert to the game view's coordinates.
    [self removeTouchBridge];
    UIWindow *overlay = [[NCLRTouchOverlayWindow alloc] initWithWindowScene:scene];
    if (legacyTouch) overlay.frame = [window convertRect:window.bounds toCoordinateSpace:scene.coordinateSpace];
    overlay.windowLevel = UIWindowLevelNormal + 1;
    overlay.backgroundColor = UIColor.clearColor;
    UIViewController *root = [NCLRTouchOverlayController new];
    NCLRTouchForwarder *forwarder = [[NCLRTouchForwarder alloc] initWithFrame:window.bounds];
    forwarder.gameView = game;
    forwarder.sharedMouseContacts = self.phoneMouseContacts;
    root.view = forwarder;
    overlay.rootViewController = root;
    self.touchOverlayWindow = overlay;
    self.touchForwarder = forwarder;
    self.touchForwarderWindow = window;
    window.userInteractionEnabled = YES;
    game.userInteractionEnabled = YES;
    game.multipleTouchEnabled = YES;
    [self setTouchOverlayEnabled:YES];
    if (!window.isKeyWindow) [window makeKeyWindow];
    NCLRLog(@"touch diag: bridge installed gameFrame=%@ overlayFrame=%@ hidden=%d key=%d",
            NSStringFromCGRect(window.frame), NSStringFromCGRect(overlay.frame), overlay.hidden, window.isKeyWindow);
    if (!self.touchBridgeLogged) {
        self.touchBridgeLogged = YES;
        NCLRLog(@"touch bridge: iOS %ld target=%@(overlay) viewClass=%@ key=%d",
                (long)NSProcessInfo.processInfo.operatingSystemVersion.majorVersion,
                NSStringFromClass(overlay.class),
                NSStringFromClass(game.class), window.isKeyWindow);
    }
}

- (void)refreshPointerLock {
    UIWindow *window = [self keyWindowForPointer];
    UIWindowScene *scene = window.windowScene;
    BOOL focused = self.running && NCLRHardwareGameActive && ![NCLRMenuRuntime visible] && window.isKeyWindow &&
        [NSStringFromClass(window.class) containsString:@"Winit"] &&
        scene.activationState == UISceneActivationStateForegroundActive &&
        UIApplication.sharedApplication.applicationState == UIApplicationStateActive &&
        !window.rootViewController.presentedViewController;
    UIWindow *gameWindow = focused ? window : nil;
    BOOL active = focused && self.mouse != nil && !self.imeActive;
    BOOL mouseLook = active && horizon_ios_pointer_hidden() != 0;
    // Horizon PE: the phone's pointer is winit's GCMouse capture, not a UIKit
    // pointer lock; the shell only keeps the lock protocol for iPad.
    BOOL isPhone = UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPhone;
    // iPad menus need absolute UIKit coordinates even with a custom cursor skin.
    BOOL desired = !isPhone && mouseLook;
    BOOL held = active && scene.pointerLockState.isLocked;
    BOOL windowChanged = gameWindow != self.gamePointerWindow;
    BOOL requestChanged = windowChanged || desired != self.lockDesired;
    BOOL gameCursor = focused && !self.imeActive &&
        (NCLRVirtualMouseActive() || held || (active && self.legacyMenuUsesRelativeMotion));
    BOOL cursorChanged = gameCursor != self.virtualCursorVisible;
    self.virtualCursorVisible = gameCursor;
    if (!requestChanged && held == self.lockHeld && mouseLook == self.mouseLook
        && active == self.mouseInputActive && !cursorChanged) return;

    self.gamePointerWindow = gameWindow;
    self.lockDesired = desired;
    self.lockHeld = held;
    self.mouseLook = mouseLook;
    self.mouseInputActive = active;
    if (windowChanged) {
        self.cursorReady = NO;
        self.legacyMenuUsesRelativeMotion = NO;
        self.legacyMenuReceivedHover = NO;
    }
    [self releaseAllButtons];
    if (held && !mouseLook) {
        [self publishMenuCursorInView:gameWindow.rootViewController.view];
    }
    horizon_ios_set_locked_mouse_cursor(gameCursor ? 1 : 0);
    if (requestChanged && !isPhone) [self requestPointerLock];
    NCLRLog(@"pointer: request=%d locked=%d look=%d", desired, held, mouseLook);
}

- (BOOL)usesHardwareButtons {
    return self.mouseInputActive && (self.lockHeld || self.mouseLook || self.legacyMenuUsesRelativeMotion);
}

- (void)reconcileButtons {
    if (UIApplication.sharedApplication.applicationState != UIApplicationStateActive) return;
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
    if (![self usesHardwareButtons]) {
        if (!mouse.mouseInput.leftButton.isPressed) self.leftLockout = NO;
        if (!mouse.mouseInput.rightButton.isPressed) self.rightLockout = NO;
        if (!mouse.mouseInput.middleButton.isPressed) self.middleLockout = NO;
        return;
    }
    [self reconcileButton:0 pressed:mouse.mouseInput.leftButton.isPressed || (self.directMouseButtons & UIEventButtonMaskPrimary)
                  lockout:&_leftLockout];
    [self reconcileButton:1 pressed:mouse.mouseInput.rightButton.isPressed || (self.directMouseButtons & UIEventButtonMaskSecondary)
                  lockout:&_rightLockout];
    [self reconcileButton:2 pressed:mouse.mouseInput.middleButton.isPressed || (self.directMouseButtons & UIEventButtonMaskForButtonNumber(3))
                  lockout:&_middleLockout];
}

- (void)releaseAllButtons {
    self.directMouseButtons = 0;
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
    if (down && ([NCLRMenuRuntime visible] || UIApplication.sharedApplication.applicationState != UIApplicationStateActive)) return;
    BOOL *slot = NULL;
    switch (button) {
        case 0: slot = &_leftDown; break;
        case 1: slot = &_rightDown; break;
        case 2: slot = &_middleDown; break;
        default: return;
    }
    if (*slot == down) return;
    *slot = down;
    // Horizon PE: a real mouse is the pointer, so the touch-driven one never
    // sends a second click beside it.
    if (NCLRHardwareGameActive && GCMouse.mice.count == 0 && !NCLRVirtualMouseMode) {
        horizon_ios_hardware_mouse_button(button, down ? 1 : 0);
    }
    if (!down && self.lockDesired && !self.lockHeld) {
        // A click is the user gesture iPadOS wants before it grants back a lock
        // it dropped, and the field rule is to ask on the release: asking on
        // the press flips the pointer path in the middle of the click and
        // strands its release on the other one.
        [self requestPointerLock];
    }
}

- (void)detachMouse {
    // The mouse's blocks belong to winit's GameController handler now; see
    // detachKeyboard.
    self.mouse = nil;
    for (int button = 0; button < 3; button++) {
        [self setButton:button down:NO];
    }
    self.leftLockout = NO;
    self.rightLockout = NO;
    self.middleLockout = NO;
    self.cursorReady = NO;
    self.legacyMenuReceivedHover = NO;
    self.legacyMenuUsesRelativeMotion = NO;
}

- (void)applyMotionDX:(float)deltaX dy:(float)deltaY {
    if (!self.mouse || !isfinite(deltaX) || !isfinite(deltaY) ||
        (deltaX == 0 && deltaY == 0)) return;
    if ((horizon_ios_pointer_hidden() != 0) != self.mouseLook && !self.imeActive) {
        [self refreshPointerLock];
    }
    if (!self.mouseInputActive || !self.gamePointerWindow.isKeyWindow) return;
    if (self.mouseLook) {
        double dx = NCLRMouseSwapAxes ? deltaY : deltaX;
        double dy = -(NCLRMouseSwapAxes ? deltaX : deltaY);
        if (NCLRMouseInvertX) dx = -dx;
        if (NCLRMouseInvertY) dy = -dy;
        horizon_ios_hardware_mouse_delta(dx * NCLRMouseSensitivity, dy * NCLRMouseSensitivity);
    } else if (self.lockHeld || (NCLRCurrentInputRoute() == NCLRInputRouteLegacyPhone && !self.legacyMenuReceivedHover)) {
        if (!self.lockHeld && !self.legacyMenuUsesRelativeMotion) {
            self.legacyMenuUsesRelativeMotion = YES;
            horizon_ios_set_locked_mouse_cursor(1);
            NCLRLog(@"input: using iPhone relative menu cursor until UIKit hover arrives");
        }
        UIView *view = self.gamePointerWindow.rootViewController.view;
        if (!self.cursorReady) [self publishMenuCursorInView:view];
        self.cursor = CGPointMake(self.cursor.x + deltaX, self.cursor.y - deltaY);
        [self publishMenuCursorInView:view];
    }
}

- (void)handlePointerEvent:(UIEvent *)event {
    if (!self.mouse || (event.type != UIEventTypeHover && event.type != UIEventTypeTouches)) return;
    if (NCLRVirtualMouseMode && GCMouse.mice.count == 0) return;
    [self refreshPointerLock];
    UIWindow *window = self.gamePointerWindow;
    if (!self.mouseInputActive || self.lockHeld || self.mouseLook || !window) return;
    if (self.legacyMenuUsesRelativeMotion &&
        (event.type != UIEventTypeHover || self.leftDown || self.rightDown || self.middleDown)) return;
    UIView *view = window.rootViewController.view;
    if (!view) return;
    NSSet<UITouch *> *touches = [event touchesForWindow:window];
    if (self.touchForwarderWindow == window && !self.touchOverlayWindow.hidden) {
        NSSet<UITouch *> *overlayTouches = [event touchesForWindow:self.touchOverlayWindow];
        if (overlayTouches.count) touches = [touches ?: [NSSet set] setByAddingObjectsFromSet:overlayTouches];
    }
    UITouch *pointer = nil;
    BOOL buttonEdge = NO;
    BOOL contactDown = NO;
    for (UITouch *touch in touches) {
        if (event.type == UIEventTypeHover) {
            if (touch.type != UITouchTypePencil &&
                (touch.phase == UITouchPhaseRegionEntered || touch.phase == UITouchPhaseRegionMoved)) {
                pointer = touch;
            }
            continue;
        }
        if (touch.type != UITouchTypeIndirectPointer) continue;
        switch (touch.phase) {
            case UITouchPhaseBegan:
                buttonEdge = YES;
                contactDown = YES;
                pointer = touch;
                break;
            case UITouchPhaseMoved:
                contactDown = YES;
                pointer = touch;
                break;
            case UITouchPhaseStationary:
                contactDown = YES;
                break;
            case UITouchPhaseEnded:
                buttonEdge = YES;
                if (!pointer) pointer = touch;
                break;
            case UITouchPhaseCancelled:
                buttonEdge = YES;
                break;
            default:
                break;
        }
    }
    if (pointer) {
        if (event.type == UIEventTypeHover && NCLRCurrentInputRoute() == NCLRInputRouteLegacyPhone) {
            self.legacyMenuReceivedHover = YES;
            if (self.legacyMenuUsesRelativeMotion) {
                self.legacyMenuUsesRelativeMotion = NO;
                horizon_ios_set_locked_mouse_cursor(0);
            }
        }
        UIWindow *source = pointer.window ?: window;
        CGPoint point = [pointer locationInView:source];
        if (source != window) point = [source convertPoint:point toWindow:window];
        self.cursor = [view convertPoint:point fromView:window];
        self.cursorReady = YES;
        [self publishMenuCursorInView:view];
    }
    if (!self.touchForwarder.mouseContact && (buttonEdge || (pointer && event.type == UIEventTypeHover))) {
        UIEventButtonMask mask = buttonEdge && !contactDown ? 0 : event.buttonMask;
        [self reconcileButton:0 pressed:(mask & UIEventButtonMaskPrimary) != 0 lockout:&_leftLockout];
        [self reconcileButton:1 pressed:(mask & UIEventButtonMaskSecondary) != 0 lockout:&_rightLockout];
        [self reconcileButton:2 pressed:(mask & UIEventButtonMaskForButtonNumber(3)) != 0
                   lockout:&_middleLockout];
    }
}
@end

// The Rust selection is also used by ModList and the community inventory.
// Resolve without calling NCLRStore.shared during its own initial reload.
static NSString *NCLRModListDirectory(void) {
    char *name = horizon_ios_java_mod_directory();
    NSString *relative = [NSString stringWithUTF8String:name];
    nclr_community_free(name);
    if (!relative.length) return NCLRInstanceHome();
    NSString *directory = [NCLRInstanceHome() stringByAppendingPathComponent:relative];
    NCLRCreateDirectory(directory);
    return directory;
}

static NSString *NCLRModSwitchesPath(void) {
    return [NCLRModListDirectory() stringByAppendingPathComponent:@"horizon-mods.txt"];
}

#pragma mark - WASM memory

static NSString *const kNCLRWasmMemoryMibKey = @"NCLRWasmMemoryMib";
static NSString *const kNCLRGuestStackKey = @"NCLRGuestStackMiB";

static NSInteger NCLRGuestStackMiB(void) {
    NSInteger mib = [NSUserDefaults.standardUserDefaults integerForKey:kNCLRGuestStackKey];
    return mib == 32 || mib == 128 ? mib : 64;
}

// Queue state belongs to the main thread. A single compiler bounds peak memory.
// Jobs contain immutable file paths and digests, never references to the selected
// instance or its mutable mod list. The Rust worker verifies the bytes again.
extern int horizon_ios_wasm_cache_root(const char *path);
extern int horizon_ios_precompile_mod(const char *path);
static NSString *const NCLRWasmProgress = @"NCLRWasmProgress";
static NSMutableArray<NSDictionary *> *NCLRWasmJobs;
static NSDictionary *NCLRWasmCurrent;
static BOOL NCLRWasmPaused;
static NSUInteger NCLRWasmFinished;
static NSString *const NCLRWasmInterrupted = @"NCLRWasmPrecompilePending";

static void NCLRSetWasmStack(void) {
    NSInteger guestStack = NCLRGuestStackMiB();
    setenv("NCLR_GUEST_STACK_MIB", guestStack == 32 ? "32" : guestStack == 128 ? "128" : "64", 1);
}

static BOOL NCLRWasmBusy(void) {
    return NCLRWasmCurrent != nil || NCLRWasmJobs.count > 0;
}

static void NCLRWasmNotify(void) {
    // A bulk import can enqueue many mods in a single turn. Refresh rows once.
    static BOOL pending;
    if (pending) return;
    pending = YES;
    dispatch_async(dispatch_get_main_queue(), ^{
        pending = NO;
        [NSNotificationCenter.defaultCenter postNotificationName:NCLRWasmProgress object:nil];
    });
}

static void NCLRWasmPump(void) {
    if (!NCLRWasmPaused && !NCLRHardwareGameActive && !NCLRWasmCurrent && NCLRWasmJobs.count) {
        NCLRWasmCurrent = NCLRWasmJobs.firstObject;
        [NCLRWasmJobs removeObjectAtIndex:0];
        NSString *path = NCLRWasmCurrent[@"path"];
        NCLRSetWasmStack();
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
            @autoreleasepool {
                double start = NSProcessInfo.processInfo.systemUptime;
                int result = horizon_ios_precompile_mod(path.fileSystemRepresentation);
                double elapsed = NSProcessInfo.processInfo.systemUptime - start;
                dispatch_async(dispatch_get_main_queue(), ^{
                    NCLRLog(@"wasm precompile: %@ compiled=%d time=%.3fs",
                            result < 0 ? @"fallback" : result ? @"saved" : @"hit", MAX(0, result), elapsed);
                    NCLRWasmCurrent = nil;
                    NCLRWasmFinished++;
                    NCLRWasmPump();
                });
            }
        });
    }
    if (!NCLRWasmBusy()) [NSUserDefaults.standardUserDefaults removeObjectForKey:NCLRWasmInterrupted];
    NCLRWasmNotify();
}

static void NCLRDropPendingWasm(NSString *path) {
    if (!NCLRWasmJobs.count) return;
    NSUInteger idx = [NCLRWasmJobs indexOfObjectPassingTest:
        ^BOOL(NSDictionary *pending, NSUInteger index, BOOL *stop) {
            return [pending[@"path"] isEqual:path];
        }];
    if (idx == NSNotFound) return;
    [NCLRWasmJobs removeObjectAtIndex:idx];
    NCLRWasmPump();
}

static void NCLRQueueWasm(NSString *path, NSString *digest) {
    if (!NCLRWasmJobs || !path.isAbsolutePath || !digest.length) return;
    NSDictionary *job = @{@"path": path, @"hash": digest, @"stack": @(NCLRGuestStackMiB())};
    if ([NCLRWasmCurrent isEqual:job] || [NCLRWasmJobs containsObject:job]) return;
    // A queued update supersedes an older version of the same file.
    NCLRDropPendingWasm(path);
    if (!NCLRWasmBusy()) {
        NCLRWasmFinished = 0;
        [NSUserDefaults.standardUserDefaults setBool:YES forKey:NCLRWasmInterrupted];
    }
    [NCLRWasmJobs addObject:job];
    NCLRWasmPump();
}

static void NCLRResumeWasmQueue(void) {
    NCLRWasmPaused = NO;
    NCLRWasmPump();
}

static NSInteger const kNCLRWasmMemoryDefaultMib = 1024;
static NSInteger const kNCLRWasmMemoryStepMib = 256;
static NSInteger const kNCLRWasmMemoryMinimumMib = 256;
static NSInteger const kNCLRWasmMemoryMaximumMib = 4096;

// Match ModList: the last valid per-group limit in the game directory wins.
static NSInteger NCLRStoredWasmCap(void) {
    NSString *text = [NSString stringWithContentsOfFile:NCLRModSwitchesPath()
                                              encoding:NSUTF8StringEncoding error:nil];
    NSCharacterSet *ws = NSCharacterSet.whitespaceAndNewlineCharacterSet;
    NSInteger cap = 0;
    for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
        NSRange colon = [line rangeOfString:@":"];
        if (colon.location == NSNotFound) continue;
        NSString *key = [[line substringToIndex:colon.location] stringByTrimmingCharactersInSet:ws];
        if (![key isEqualToString:@"wasm.memory_cap_mib"]) continue;
        NSString *raw = [[line substringFromIndex:colon.location + 1] stringByTrimmingCharactersInSet:ws];
        NSScanner *scanner = [NSScanner scannerWithString:raw];
        NSInteger value;
        if ([scanner scanInteger:&value] && scanner.isAtEnd && value >= 1 && value <= kNCLRWasmMemoryMaximumMib)
            cap = value;
    }
    return cap;
}

static NSInteger NCLRWasmMemoryMib(void) {
    NSInteger stored = NCLRStoredWasmCap();
    if (stored) return stored;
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
    NSString *text = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil];
    if (!text && [NSFileManager.defaultManager fileExistsAtPath:path]) return;
    NSMutableArray<NSString *> *lines = [NSMutableArray array];
    for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
        NSString *key = [[line componentsSeparatedByString:@":"].firstObject
            stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
        if (line.length == 0 || [key isEqualToString:@"wasm.memory_cap_mib"]) continue;
        [lines addObject:line];
    }
    [lines addObject:[NSString stringWithFormat:@"wasm.memory_cap_mib:%ld", (long)mib]];
    [[lines componentsJoinedByString:@"\n"] writeToFile:path atomically:YES
        encoding:NSUTF8StringEncoding error:nil];
}

// Keep the file authoritative so manually configured millisecond values survive launch.
static NSString *const kNCLRCallBudgetKey = @"wasm.call_budget_ms";

static NSArray<NSNumber *> *NCLRCallBudgetPresets(void) {
    return @[@0, @500, @2000, @8000, @15000];
}

static BOOL NCLRCallBudgetLine(NSString *line, NSString **value) {
    NSRange colon = [line rangeOfString:@":"];
    if (colon.location == NSNotFound) return NO;
    NSCharacterSet *ws = NSCharacterSet.whitespaceAndNewlineCharacterSet;
    NSString *key = [[line substringToIndex:colon.location] stringByTrimmingCharactersInSet:ws];
    if (![key isEqualToString:kNCLRCallBudgetKey]) return NO;
    if (value) *value = [[line substringFromIndex:colon.location + 1] stringByTrimmingCharactersInSet:ws];
    return YES;
}

static NSInteger NCLRReadCallBudget(void) {
    NSString *text = [NSString stringWithContentsOfFile:NCLRModSwitchesPath()
                                              encoding:NSUTF8StringEncoding error:nil];
    NSInteger result = 0;
    for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
        NSString *value = nil;
        if (!NCLRCallBudgetLine(line, &value)) continue;
        NSScanner *scanner = [NSScanner scannerWithString:value];
        NSInteger ms = 0;
        if ([scanner scanInteger:&ms] && scanner.isAtEnd && ms >= 1 && ms <= 60000) result = ms;
    }
    return result;
}

static NSString *NCLRCallBudgetLabel(NSInteger ms) {
    return ms ? [NSString stringWithFormat:@"%ld ms", (long)ms] : @"自动";
}

static BOOL NCLRSaveCallBudget(NSInteger ms) {
    NSString *path = NCLRModSwitchesPath();
    NSError *error = nil;
    NSString *text = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:&error];
    if (!text && !([error.domain isEqualToString:NSCocoaErrorDomain] && error.code == NSFileReadNoSuchFileError)) {
        return NO;
    }
    NSMutableArray<NSString *> *lines = [NSMutableArray array];
    for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
        if (!NCLRCallBudgetLine(line, NULL)) [lines addObject:line];
    }
    if (ms) [lines addObject:[NSString stringWithFormat:@"%@:%ld", kNCLRCallBudgetKey, (long)ms]];
    return [[lines componentsJoinedByString:@"\n"] writeToFile:path atomically:YES
        encoding:NSUTF8StringEncoding error:nil];
}

static NSDictionary<NSString *, NSNumber *> *NCLRReadModSwitches(NSString *path) {
    NSString *text = [NSString stringWithContentsOfFile:path
                                               encoding:NSUTF8StringEncoding error:nil];
    NSMutableDictionary *switches = [NSMutableDictionary dictionary];
    NSString *prefix = @"mod.";
    for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
        if (![line hasPrefix:prefix]) continue;
        NSRange colon = [line rangeOfString:@":"];
        if (colon.location == NSNotFound) continue;
        NSString *key = [line substringWithRange:NSMakeRange(prefix.length, colon.location - prefix.length)];
        NSString *value = [[line substringFromIndex:colon.location + 1]
            stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
        switches[key] = @([value isEqualToString:@"true"]);
    }
    return switches;
}

// A nil value removes the selected switches in one atomic rewrite.
static BOOL NCLRUpdateModSwitches(NSSet<NSString *> *identifiers, NSNumber *enabled,
                                  NSSet<NSString *> *disable) {
    if (!identifiers.count) return YES;
    NSString *path = NCLRModSwitchesPath();
    NSError *error = nil;
    NSString *text = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:&error];
    if (!text) {
        if (![error.domain isEqual:NSCocoaErrorDomain] || error.code != NSFileReadNoSuchFileError) return NO;
        if (!enabled) return YES;
        text = @"";
    }
    NSMutableArray<NSString *> *lines = [NSMutableArray array];
    for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
        if ([line hasPrefix:@"mod."]) {
            NSRange colon = [line rangeOfString:@":"];
            if (colon.location != NSNotFound) {
                NSString *key = [line substringWithRange:NSMakeRange(4, colon.location - 4)];
                if ([identifiers containsObject:key] || [disable containsObject:key]) continue;
            }
        }
        [lines addObject:line];
    }
    if (enabled) {
        if (lines.count && lines.lastObject.length == 0) [lines removeLastObject];
        for (NSString *identifier in disable) {
            [lines addObject:[NSString stringWithFormat:@"mod.%@:false", identifier]];
        }
        for (NSString *identifier in identifiers) {
            [lines addObject:[NSString stringWithFormat:@"mod.%@:%@", identifier, enabled.boolValue ? @"true" : @"false"]];
        }
    }
    NSString *updated = [lines componentsJoinedByString:@"\n"];
    return [updated isEqual:text] || [updated writeToFile:path atomically:YES encoding:NSUTF8StringEncoding error:nil];
}

@implementation NCLRVirtualMouse

+ (instancetype)shared {
    static NCLRVirtualMouse *mouse;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ mouse = [[NCLRVirtualMouse alloc] init]; });
    return mouse;
}

- (void)start { [self refresh]; }

- (void)stop {
    horizon_ios_set_virtual_mouse_mode(0);
    horizon_ios_set_virtual_mouse(0);
}

- (void)attach {
    BOOL enabled = NCLRVirtualMouseActive() && NCLRHardwareGameActive &&
        NCLRHardwareInput.shared.running &&
        UIApplication.sharedApplication.applicationState == UIApplicationStateActive;
    horizon_ios_set_virtual_mouse_mode(enabled ? 1 : 0);
    horizon_ios_set_virtual_mouse_speed(NCLRVirtualSpeed);
}

- (void)refresh {
    [self attach];
    [NCLRMenuWheel.shared refresh];
    [NCLRHardwareInput.shared refreshPointerLock];
}
@end

/// Horizon PE's two-finger scroll, for the screens that take touches.
@implementation NCLRMenuWheel

+ (instancetype)shared {
    static NCLRMenuWheel *wheel;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ wheel = [[NCLRMenuWheel alloc] init]; });
    return wheel;
}

- (UIWindow *)hostWindow {
    UIWindow *overlay = NCLRHardwareInput.shared.touchOverlayWindow;
    if (overlay && !overlay.hidden) return overlay;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (window.hidden || window.alpha < 0.01) continue;
            if (![NSStringFromClass(window.class) containsString:@"Winit"]) continue;
            return window;
        }
    }
    return nil;
}

- (void)refresh {
    if (NCLRVirtualMouseActive() ||
        UIApplication.sharedApplication.applicationState != UIApplicationStateActive) {
        // The engine virtual pointer owns these contacts.
        [self detach];
        return;
    }
    UIWindow *window = [self hostWindow];
    if (!window) {
        [self detach];
        return;
    }
    if (self.pan && self.host == window) return;
    [self detach];
    self.pan = [[UIPanGestureRecognizer alloc] initWithTarget:self action:@selector(panned:)];
    self.pan.minimumNumberOfTouches = 2;
    self.pan.maximumNumberOfTouches = 2;
    self.pan.cancelsTouchesInView = NO;
    self.pan.delaysTouchesBegan = NO;
    self.pan.delaysTouchesEnded = NO;
    self.pan.allowedTouchTypes = @[@(UITouchTypeDirect)];
    self.pan.delegate = self;
    [window addGestureRecognizer:self.pan];
    self.host = window;
}

- (void)detach {
    if (self.pan) {
        [self.pan.view removeGestureRecognizer:self.pan];
        self.pan = nil;
    }
    self.host = nil;
    self.x = 0.0;
    self.y = 0.0;
}

- (BOOL)gestureRecognizer:(UIGestureRecognizer *)gestureRecognizer
       shouldReceiveTouch:(UITouch *)touch {
    (void)gestureRecognizer;
    if (NCLRVirtualMouseActive()) return NO;
    for (UIView *view = touch.view; view; view = view.superview) {
        if ([view isKindOfClass:UIControl.class] || [view isKindOfClass:UITextView.class]) return NO;
    }
    return YES;
}

- (BOOL)gestureRecognizer:(UIGestureRecognizer *)gestureRecognizer
    shouldRecognizeSimultaneouslyWithGestureRecognizer:(UIGestureRecognizer *)other {
    (void)gestureRecognizer;
    (void)other;
    return YES;
}

- (void)panned:(UIPanGestureRecognizer *)pan {
    // Only a screen that owns the fingers scrolls: in the world two fingers
    // are the game's own touch controls.
    if (NCLRVirtualMouseActive() || !horizon_ios_menu_open()) return;
    UIView *view = pan.view;
    if (!view) return;
    CGPoint translation = [pan translationInView:view];
    [pan setTranslation:CGPointZero inView:view];
    self.x += translation.x;
    self.y += translation.y;
    CGFloat linesX = 0.0;
    CGFloat linesY = 0.0;
    while (self.x >= 18.0) { self.x -= 18.0; linesX += 1.0; }
    while (self.x <= -18.0) { self.x += 18.0; linesX -= 1.0; }
    while (self.y >= 18.0) { self.y -= 18.0; linesY += 1.0; }
    while (self.y <= -18.0) { self.y += 18.0; linesY -= 1.0; }
    if (linesX != 0.0 || linesY != 0.0) {
        // Fingers down scroll down, as a trackpad does.
        horizon_ios_hardware_mouse_scroll(linesX, -linesY);
    }
    if (pan.state == UIGestureRecognizerStateEnded ||
        pan.state == UIGestureRecognizerStateCancelled ||
        pan.state == UIGestureRecognizerStateFailed) {
        self.x = 0.0;
        self.y = 0.0;
    }
}
@end

static NSString *NCLRReportError(NSString *path, NSString *home, NSString *profile) {
    NSString *resources = [NCLRDocuments() stringByAppendingPathComponent:@"horizon-client/26.3"];
    char *failure = horizon_ios_validate_fabric_report(home.fileSystemRepresentation, profile.UTF8String,
        path.fileSystemRepresentation, resources.fileSystemRepresentation);
    if (!failure) return nil;
    NSString *message = [NSString stringWithUTF8String:failure];
    nclr_community_free(failure);
    return message ?: @"无法校验状态报告";
}

@interface NCLRMod : NSObject
@property (nonatomic, assign) NSTimeInterval modified;
@property (nonatomic, copy) NSString *wasmHash;
@property (nonatomic, copy) NSNumber *fileNumber;
@property (nonatomic, copy) NSString *name;
@property (nonatomic, copy) NSString *path;
@property (nonatomic, assign) unsigned long long size;
@property (nonatomic, assign) BOOL enabled;
@property (nonatomic, assign) BOOL versionMismatch;
@property (nonatomic, assign) BOOL jarProfile;
@property (nonatomic, assign) BOOL stateReport;
@property (nonatomic, assign) BOOL stateDeclaration;
@property (nonatomic, copy) NSString *identifier;
@property (nonatomic, copy) NSString *version;
@property (nonatomic, copy) NSString *side;
@property (nonatomic, copy) NSString *loadFailure;
@end

@implementation NCLRMod
@end

#pragma mark - Keymap

static NSString *const NCLRTouchControllerPreference = @"NCLRTouchController";
static NSString *const NCLRHardwareInputPreference = @"NCLRHardwareInputPreferences";

// Keep transparent keys visible and selectable only on the editing canvas.
static CGFloat NCLRKeypadEditorAlpha(CGFloat opacity) {
    return MAX(0.15, opacity);
}

static NSString *NCLRKeypadPath(void) {
    return [NCLRInstanceConfigHome() stringByAppendingPathComponent:@"keymap.json"];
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

static NSMutableDictionary *NCLRReadRawKeymap(void) {
    NSData *data = [NSData dataWithContentsOfFile:NCLRKeypadPath()];
    id parsed = data ? [NSJSONSerialization JSONObjectWithData:data options:NSJSONReadingMutableContainers error:nil] : nil;
    return [parsed isKindOfClass:NSMutableDictionary.class] ? parsed : [NSMutableDictionary dictionary];
}

/// The in-game panel's settings live in the same keymap.json the launcher
/// edits, so both sides see one value.
static CGFloat NCLRKeymapNumber(NSString *key, CGFloat fallback) {
    NSNumber *value = NCLRReadRawKeymap()[key];
    return [value isKindOfClass:NSNumber.class] && isfinite(value.doubleValue) ? value.doubleValue : fallback;
}

static void NCLRKeymapSetValue(NSString *key, id value) {
    NSMutableDictionary *json = NCLRReadRawKeymap();
    [json removeObjectForKey:@"invertY"];
    [json removeObjectForKey:@"useOnce"];
    json[key] = value;
    NSData *data = [NSJSONSerialization dataWithJSONObject:json
                                                   options:NSJSONWritingPrettyPrinted
                                                     error:nil];
    [data writeToFile:NCLRKeypadPath() atomically:YES];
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
    return [NCLRInstanceConfigHome() stringByAppendingPathComponent:@"touchpad.json"];
}

static NCLRTouchpadProfile *NCLRReadTouchpadProfile(void) {
    NCLRTouchpadProfile *profile = [[NCLRTouchpadProfile alloc] initWithDocumentsDirectory:NCLRInstanceConfigHome()];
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
    NSString *controllerPath = [NCLRInstanceConfigHome() stringByAppendingPathComponent:@"touch-controller.txt"];
    NSString *selected = [NSString stringWithContentsOfFile:controllerPath
                                                   encoding:NSUTF8StringEncoding error:nil];
    selected = [selected stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if ([selected isEqualToString:@"touchpad"] || [selected isEqualToString:@"keypad"]) return selected;
    if ([NCLRInstanceConfigHome() isEqualToString:NCLRDocuments()]) {
        selected = [NSUserDefaults.standardUserDefaults stringForKey:NCLRTouchControllerPreference];
        if ([selected isEqualToString:@"touchpad"] || [selected isEqualToString:@"keypad"]) {
            [selected writeToFile:controllerPath atomically:YES encoding:NSUTF8StringEncoding error:nil];
            return selected;
        }
    }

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
    [selected writeToFile:controllerPath atomically:YES encoding:NSUTF8StringEncoding error:nil];
    return selected;
}

/// Whether the native key/mouse relay runs for the controller in use: the
/// touchpad (its own layout), the launcher keypad and the legacy pixel
/// configuration (bedrock controls drawn by the engine, relayed from the
/// engine's snapshot) all hand their world touches to the shell now.
static BOOL NCLRSynthRelayActive(void) {
    NSString *controller = NCLRActiveTouchController();
    if ([controller isEqualToString:@"touchpad"] || [controller isEqualToString:@"keypad"]) return YES;
    return NCLRInputFlag(NCLRReadKeypadConfiguration(), @"experimentalPixelTouch");
}

/// The Windows arrow, drawn once into Documents: the fallback for a package
/// that still ships the 5x5 dot as NCLRMenuCursor.png.
static NSURL *NCLRArrowCursorURL(void) {
    static NSURL *url;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        NSString *path = [NCLRDocuments() stringByAppendingPathComponent:@"menu-cursor-arrow.png"];
        if (![NSFileManager.defaultManager fileExistsAtPath:path]) {
            UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat defaultFormat];
            format.scale = 1.0;
            format.opaque = NO;
            UIGraphicsImageRenderer *renderer =
                [[UIGraphicsImageRenderer alloc] initWithSize:CGSizeMake(64.0, 64.0) format:format];
            NSData *png = [renderer PNGDataWithActions:^(UIGraphicsImageRendererContext *context) {
                CGContextRef c = context.CGContext;
                CGContextSetLineJoin(c, kCGLineJoinRound);
                CGContextSetLineWidth(c, 3.0);
                CGContextBeginPath(c);
                CGContextMoveToPoint(c, 5.0, 3.0);
                CGContextAddLineToPoint(c, 5.0, 48.0);
                CGContextAddLineToPoint(c, 16.0, 37.0);
                CGContextAddLineToPoint(c, 23.0, 56.0);
                CGContextAddLineToPoint(c, 32.0, 52.5);
                CGContextAddLineToPoint(c, 25.0, 33.5);
                CGContextAddLineToPoint(c, 39.0, 33.5);
                CGContextClosePath(c);
                CGContextSetFillColorWithColor(c, UIColor.whiteColor.CGColor);
                CGContextSetStrokeColorWithColor(c, UIColor.blackColor.CGColor);
                CGContextDrawPath(c, kCGPathFillStroke);
            }];
            [png writeToFile:path atomically:YES];
        }
        url = [NSURL fileURLWithPath:path];
    });
    return url;
}

/// Whether a packaged cursor image is the small dot the old build shipped (5x5),
/// rather than a real pointer: anything this small cannot be an arrow.
static BOOL NCLRCursorImageIsDot(NSURL *url) {
    if (!url) return YES;
    CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
    if (!source) return YES;
    NSDictionary *properties =
        CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source, 0, NULL));
    CFRelease(source);
    NSUInteger width = [properties[(__bridge NSString *)kCGImagePropertyPixelWidth] unsignedIntegerValue];
    NSUInteger height = [properties[(__bridge NSString *)kCGImagePropertyPixelHeight] unsignedIntegerValue];
    return width == 0 || height == 0 || (width <= 8 && height <= 8);
}

static NSURL *NCLRCustomMouseCursorURL(void) {
    return [NSURL fileURLWithPath:[NCLRDocuments() stringByAppendingPathComponent:@"mouse-cursor.png"]];
}

static NSData *NCLRReadMouseCursorPNG(NSURL *url) {
    NSNumber *size = nil;
    if (![url getResourceValue:&size forKey:NSURLFileSizeKey error:nil]
        || size.unsignedLongLongValue == 0 || size.unsignedLongLongValue > 2 * 1024 * 1024) {
        return nil;
    }
    NSData *data = [NSData dataWithContentsOfURL:url];
    if (!data.length || data.length > 2 * 1024 * 1024) return nil;
    CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
    if (!source) return nil;
    BOOL valid = NO;
    if (CFEqual(CGImageSourceGetType(source) ?: CFSTR(""), (__bridge CFStringRef)UTTypePNG.identifier)) {
        NSDictionary *properties = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source, 0, NULL));
        NSUInteger width = [properties[(__bridge NSString *)kCGImagePropertyPixelWidth] unsignedIntegerValue];
        NSUInteger height = [properties[(__bridge NSString *)kCGImagePropertyPixelHeight] unsignedIntegerValue];
        if (width > 0 && height > 0 && width <= 256 && height <= 256) {
            CGImageRef image = CGImageSourceCreateImageAtIndex(source, 0, NULL);
            valid = image && CGImageSourceGetStatusAtIndex(source, 0) == kCGImageStatusComplete;
            if (image) CGImageRelease(image);
        }
    }
    CFRelease(source);
    return valid ? data : nil;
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
@property (nonatomic, assign) CGFloat virtualMouseSpeed;
@property (nonatomic, assign) CGFloat mouseLookSensitivity;
@property (nonatomic, assign) NCLRMouseCursorStyle mouseCursorStyle;
@property (nonatomic, assign) BOOL virtualMouse;
@property (nonatomic, assign) BOOL showTouchCursor;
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
        preferences.mouseSensitivity = NCLRInputSensitivity(json, @"mouseSensitivity", 1.5, 0.5, 10.0);
        preferences.virtualMouseSpeed = NCLRInputSensitivity(json, @"virtualMouseSpeed",
            json[@"mouseSensitivity"] ? preferences.mouseSensitivity : 1.0, 0.5, 10.0);
        preferences.mouseLookSensitivity = NCLRInputSensitivity(json, @"mouseLookSensitivity", 1.0, 0.5, 10.0);
        preferences.mouseCursorStyle = NCLRUsesPhoneMouseCapture() ? NCLRMouseCursorDot : NCLRMouseCursorSystem;
        NSNumber *cursorStyle = stored[@"mouseCursorStyle"];
        if ([cursorStyle isKindOfClass:NSNumber.class]
            && cursorStyle.integerValue >= NCLRMouseCursorDot
            && cursorStyle.integerValue <= NCLRMouseCursorCustom) {
            preferences.mouseCursorStyle = cursorStyle.integerValue;
        }
        preferences.showTouchCursor = NCLRInputFlag(json, @"showTouchCursor");
        preferences.virtualMouse = NCLRInputFlag(json, @"virtualMouse") ||
            NCLRFlagFile(@"virtual-mouse.txt");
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
    NCLRVirtualSpeed = self.virtualMouseSpeed;
    NCLRVirtualMouseMode = self.virtualMouse;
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
        @"virtualMouseSpeed": @(self.virtualMouseSpeed),
        @"mouseLookSensitivity": @(self.mouseLookSensitivity),
        @"mouseCursorStyle": @(self.mouseCursorStyle),
        @"virtualMouse": @(self.virtualMouse),
        @"showTouchCursor": @(self.showTouchCursor),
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
/// Per-key opacity (`keyOpacities` in keymap.json), 0.0-1.0; missing is 100%.
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSNumber *> *keyOpacities;
@property (nonatomic, copy) NSString *touchMode;
@property (nonatomic, assign) BOOL splitControls;
@property (nonatomic, assign) BOOL dynamicJoystick;
@property (nonatomic, assign) BOOL joystickSafeZone;
@property (nonatomic, assign) CGFloat joystickSafeScale;
@property (nonatomic, assign) NSInteger layoutVersion;
@property (nonatomic, assign) BOOL leftHanded;
@property (nonatomic, assign) BOOL joystickSprint;
@property (nonatomic, assign) CGFloat sensitivity;
@property (nonatomic, assign) CGFloat joystickDeadzone;
@property (nonatomic, assign) BOOL sprintButton;
@property (nonatomic, assign) NSInteger buttonStyle;
@property (nonatomic, assign) BOOL iconLabels;
/// Images the player gave keypad buttons (`art` in keymap.json): key id ->
/// a file name in `Documents/touchpad-backgrounds/`.
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSString *> *art;
/// Keypad buttons that press a combination (`combinations` in keymap.json):
/// key id -> the key names, in the order they go down.
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSArray<NSString *> *> *combinations;
/// The player's own captions for keypad buttons, by key id (`labels` in
/// keymap.json): a button reads what they typed instead of the key name.
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSString *> *labels;
/// The menu pointer's L and R per controller ("touchpad"/"keypad"), as
/// `{"touchpad": {"l": [x, y], "r": [x, y], "scale": 1.0}, ...}` of screen
/// fractions.
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSMutableDictionary *> *menuButtons;
@property (nonatomic, strong) NSMutableSet<NSString *> *hiddenKeys;
@property (nonatomic, strong) NSMutableArray<NSMutableDictionary *> *menuKeys;
+ (instancetype)shared;
- (BOOL)showsMenuPointer;
- (BOOL)isHidden:(NSString *)key;
- (void)setHidden:(BOOL)hidden forKey:(NSString *)key;
- (void)applyPreset:(NSString *)preset;
- (void)load;
- (void)save;
- (BOOL)saveWithError:(NSError **)error;
- (NSString *)path;
- (void)addKey:(NSString *)key label:(NSString *)label;
- (CGFloat)opacityForKey:(NSString *)key;
- (void)setOpacity:(CGFloat)opacity forKey:(NSString *)key;
- (NSString *)addMenuKey:(NSString *)key label:(NSString *)label screen:(NSInteger)screen;
- (NSString *)labelForCanvasKey:(NSString *)key;
/// Whether a touch at `point` (points) lands on a control the game draws for
/// the current layout. Keeps the virtual-mouse drag from also turning the
/// view when the finger starts on the joystick or a button.
- (BOOL)touchesControlAtPoint:(CGPoint)point inSize:(CGSize)size;
- (BOOL)isMenuCanvasKey:(NSString *)key;
- (void)setCombination:(nullable NSArray<NSString *> *)keys forKey:(NSString *)key;
- (nullable NSString *)artForKey:(NSString *)key;
- (void)setArt:(nullable NSString *)file forKey:(NSString *)key;
- (nullable NSString *)canvasLabelForKey:(NSString *)key;
- (void)setCanvasLabel:(NSString *)label forKey:(NSString *)key;
- (CGPoint)menuButtonCentre:(NSInteger)index controller:(NSString *)controller;
- (void)setMenuButtonCentre:(CGPoint)centre index:(NSInteger)index controller:(NSString *)controller;
- (CGFloat)menuButtonScaleForController:(NSString *)controller;
- (void)setMenuButtonScale:(CGFloat)scale controller:(NSString *)controller;
- (void)resetLayout;
@end


static UIColor *NCLRLayoutAccent(void) {
    return [UIColor colorWithRed:0.32 green:0.85 blue:0.71 alpha:1.0];
}

static void NCLRStyleLayoutSlider(UISlider *slider) {
    static UIImage *thumb;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        UIGraphicsImageRenderer *renderer = [[UIGraphicsImageRenderer alloc] initWithSize:CGSizeMake(18, 18)];
        thumb = [renderer imageWithActions:^(UIGraphicsImageRendererContext *context) {
            [[UIColor colorWithWhite:0.25 alpha:0.28] setFill];
            CGContextFillEllipseInRect(context.CGContext, CGRectMake(0, 0, 18, 18));
            [[UIColor colorWithWhite:0.98 alpha:1] setFill];
            CGContextFillEllipseInRect(context.CGContext, CGRectMake(1, 1, 16, 16));
        }];
    });
    [slider setThumbImage:thumb forState:UIControlStateNormal];
    [slider setThumbImage:thumb forState:UIControlStateHighlighted];
}

static CGFloat NCLRGameViewportAspect(UIView *view) {
    CGSize size = view.window.bounds.size;
    if (size.width < 1 || size.height < 1) size = UIScreen.mainScreen.bounds.size;
    return MAX(size.width, size.height) / MAX(1, MIN(size.width, size.height));
}

static CGSize NCLRLayoutGUI(void) {
    CGSize native = UIScreen.mainScreen.nativeBounds.size;
    CGFloat width = MAX(native.width, native.height), height = MIN(native.width, native.height);
    CGFloat scale = MAX(1, floor(MIN(width / 320, height / 240)));
    return CGSizeMake(ceil(width / scale), ceil(height / scale));
}

static CGPoint NCLRDefaultMenuCenter(NSInteger index, CGFloat scale) {
    CGSize gui = NCLRLayoutGUI();
    CGFloat edge = MAX(16, MIN(24, gui.height * 0.25)) * scale;
    CGFloat inset = index == 0 ? edge * 1.5 + 16 : edge * 0.5 + 8;
    return CGPointMake(1 - inset / gui.width, 0.42 + edge * 0.5 / gui.height);
}

static CGRect NCLRMenuPairRect(UIView *canvas, NSString *controller, NSInteger index) {
    CGSize area = canvas.bounds.size;
    CGSize gui = NCLRLayoutGUI();
    CGFloat scale = [NCLRKeymap.shared menuButtonScaleForController:controller];
    CGFloat side = MAX(16, MIN(24, gui.height * 0.25)) * scale * area.height / gui.height;
    CGPoint center = [NCLRKeymap.shared menuButtonCentre:index controller:controller];
    return CGRectMake(MAX(0, MIN(area.width - side, center.x * area.width - side * 0.5)),
                      MAX(0, MIN(area.height - side, center.y * area.height - side * 0.5)), side, side);
}

static BOOL NCLRKeypadDirection(NSString *key) {
    return [@[@"forward", @"back", @"left", @"right"] containsObject:key];
}

static BOOL NCLRKeypadMirrored(NSString *key) {
    return NCLRKeymap.shared.leftHanded && [@[@"move", @"sprint", @"jump", @"sneak", @"attack",
        @"use", @"chat", @"pause", @"settings", @"inventory", @"debug", @"perspective",
        @"offhand", @"shield", @"keyboard"] containsObject:key];
}

static CGRect NCLRKeypadBounds(NSString *key, CGSize viewport) {
    NCLRKeymap *map = NCLRKeymap.shared;
    NSDictionary *position = map.positions[key];
    if (!position || viewport.height <= 0 || viewport.width <= 0) return CGRectZero;
    BOOL menu = NCLRIsMenuKey(key) || [map isMenuCanvasKey:key];
    CGFloat unit = viewport.height * (menu ? 1 : MAX(0.5, MIN(2.5, map.buttonSize)));
    CGFloat cap = MIN(viewport.height, viewport.width);
    CGFloat width = MIN(cap, NCLRKeyWidthForPosition(position, key) * unit);
    CGFloat height = MIN(cap, [position[@"size"] doubleValue] * unit);
    CGFloat horizontal = MAX(0.025, MIN(0.975, [position[@"x"] doubleValue]));
    CGFloat vertical = MAX(0.025, MIN(0.975, [position[@"y"] doubleValue]));
    if (NCLRKeypadMirrored(key)) horizontal = 1 - horizontal;
    CGFloat left = horizontal * viewport.width - width * 0.5;
    CGFloat top = vertical * viewport.height - height * 0.5;
    if (![map isMenuCanvasKey:key]) {
        left = MAX(0, MIN(viewport.width - width, left));
        top = MAX(0, MIN(viewport.height - height, top));
    }
    return CGRectMake(left, top, width, height);
}

@implementation NCLRKeymap
- (BOOL)showsMenuPointer {
    return NCLRVirtualMouseActive();
}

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
    self.joystickSafeScale = 1.5;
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
        self.buttonSize = MAX(0.5, MIN(2.5, size.doubleValue));
    }
    NSString *mode = NCLRString(json[@"touchMode"]);
    if (mode.length > 0) {
        self.touchMode = mode;
    }
    NSNumber *splitControls = json[@"splitControls"];
    if ([splitControls isKindOfClass:NSNumber.class]) self.splitControls = splitControls.boolValue;
    self.joystickSafeZone = [json[@"joystickSafeZone"] isEqual:@YES];
    NSNumber *safeScale = json[@"joystickSafeScale"];
    if ([safeScale isKindOfClass:NSNumber.class] && isfinite(safeScale.doubleValue)) {
        self.joystickSafeScale = MAX(1.0, MIN(2.5, safeScale.doubleValue));
    }
    NSNumber *dynamic = json[@"dynamicJoystick"];
    if ([dynamic isKindOfClass:[NSNumber class]]) {
        self.dynamicJoystick = dynamic.boolValue;
    }
    NSNumber *left = json[@"leftHanded"];
    if ([left isKindOfClass:[NSNumber class]]) self.leftHanded = left.boolValue;
    NSNumber *joystickSprint = json[@"joystickSprint"];
    if ([joystickSprint isKindOfClass:[NSNumber class]]) self.joystickSprint = joystickSprint.boolValue;
    NSNumber *sensitivity = json[@"sensitivity"];
    if ([sensitivity isKindOfClass:[NSNumber class]]) {
        self.sensitivity = MAX(0.5, MIN(NCLRTouchpadMaximumSensitivity, sensitivity.doubleValue));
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
    self.art = [NSMutableDictionary dictionary];
    if ([json[@"art"] isKindOfClass:NSDictionary.class]) {
        for (NSString *key in json[@"art"]) {
            NSString *file = json[@"art"][key];
            if ([file isKindOfClass:NSString.class] && file.length > 0) self.art[key] = file;
        }
    }
    self.combinations = [NSMutableDictionary dictionary];
    if ([json[@"combinations"] isKindOfClass:NSDictionary.class]) {
        for (NSString *key in json[@"combinations"]) {
            NSArray *names = json[@"combinations"][key];
            if (![names isKindOfClass:NSArray.class] || names.count == 0) continue;
            NSMutableArray *clean = [NSMutableArray array];
            for (id name in names) {
                if ([name isKindOfClass:NSString.class] && [name length] > 0) [clean addObject:name];
            }
            if (clean.count) self.combinations[key] = clean;
        }
    }
    self.labels = [NSMutableDictionary dictionary];
    if ([json[@"labels"] isKindOfClass:NSDictionary.class]) {
        for (NSString *key in json[@"labels"]) {
            NSString *text = json[@"labels"][key];
            if ([text isKindOfClass:NSString.class] && text.length > 0) self.labels[key] = text;
        }
    }
    self.keyOpacities = [NSMutableDictionary dictionary];
    if ([json[@"keyOpacities"] isKindOfClass:NSDictionary.class]) {
        for (NSString *key in json[@"keyOpacities"]) {
            NSNumber *value = json[@"keyOpacities"][key];
            if (key.length == 0 || ![value isKindOfClass:NSNumber.class] ||
                !isfinite(value.doubleValue)) continue;
            self.keyOpacities[key] = @(MAX(0.0, MIN(1.0, value.doubleValue)));
        }
    }
    NSMutableDictionary *pairs = [json[@"menuButtons"] isKindOfClass:NSDictionary.class]
        ? [json[@"menuButtons"] mutableCopy] : [NSMutableDictionary dictionary];
    for (NSString *name in pairs.allKeys) {
        if ([pairs[name] isKindOfClass:NSDictionary.class]) pairs[name] = [pairs[name] mutableCopy];
    }
    self.menuButtons = pairs;
    NSNumber *buttonStyle = json[@"buttonStyle"];
    if ([buttonStyle isKindOfClass:[NSNumber class]]) {
        self.buttonStyle = buttonStyle.integerValue == 1 ? 1 : 0;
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
    // A dynamic joystick may be started anywhere in its half of the lower
    // screen, while the saved `move` rect only names its resting place.
    BOOL joystickSide = self.leftHanded ? point.x > size.width * 0.5
                                       : point.x < size.width * 0.5;
    if (self.dynamicJoystick && joystickSide && point.y > size.height * 0.35) {
        return YES;
    }
    for (NSString *key in self.positions) {
        if ([self.hiddenKeys containsObject:key] || [self.deletedKeys containsObject:key]) continue;
        if (NCLRIsMenuKey(key) || [self isMenuCanvasKey:key] || NCLRKeypadDirection(key)) continue;
        CGRect box = CGRectInset(NCLRKeypadBounds(key, size), -6.0, -6.0);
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
    NSMutableDictionary *json = NCLRReadRawKeymap();
    [json removeObjectForKey:@"invertY"];
    [json removeObjectForKey:@"useOnce"];
    [json removeObjectForKey:@"opacity"];
    json[@"layoutVersion"] = @(self.layoutVersion);
    json[@"buttonSize"] = @(self.buttonSize);
    json[@"touchMode"] = self.touchMode ?: @"crosshair";
    json[@"splitControls"] = @(self.splitControls);
    json[@"dynamicJoystick"] = @(self.dynamicJoystick);
    json[@"joystickSafeZone"] = @(self.joystickSafeZone);
    json[@"joystickSafeScale"] = @(self.joystickSafeScale);
    json[@"leftHanded"] = @(self.leftHanded);
    json[@"joystickSprint"] = @(self.joystickSprint);
    json[@"sensitivity"] = @(self.sensitivity);
    json[@"joystickDeadzone"] = @(self.joystickDeadzone);
    json[@"sprintButton"] = @(self.sprintButton);
    json[@"buttonStyle"] = @(self.buttonStyle);
    json[@"menuButtons"] = self.menuButtons ?: @{};
    json[@"labels"] = self.labels ?: @{};
    json[@"combinations"] = self.combinations ?: @{};
    json[@"art"] = self.art ?: @{};
    json[@"iconLabels"] = @(self.iconLabels);
    json[@"hidden"] = self.hiddenKeys.allObjects ?: @[];
    json[@"deletedKeys"] = self.deletedKeys.allObjects ?: @[];
    json[@"menuKeys"] = self.menuKeys ?: @[];
    json[@"bindings"] = self.bindings ?: @{};
    json[@"layout"] = self.positions ?: @{};
    json[@"keyOpacities"] = self.keyOpacities ?: @{};
    json[@"triggerModes"] = self.triggerModes ?: @{};
    json[@"swipeThrough"] = self.swipeThroughKeys.allObjects ?: @[];
    NSData *data = [NSJSONSerialization dataWithJSONObject:json
                                                   options:NSJSONWritingPrettyPrinted
                                                     error:error];
    return data && [data writeToFile:self.path options:NSDataWritingAtomic error:error];
}

- (nullable NSString *)artForKey:(NSString *)key {
    return key.length ? self.art[key] : nil;
}

- (void)setArt:(nullable NSString *)file forKey:(NSString *)key {
    if (key.length == 0) return;
    if (file.length == 0) [self.art removeObjectForKey:key];
    else self.art[key] = file;
    [self save];
}

- (CGFloat)opacityForKey:(NSString *)key {
    NSNumber *value = key.length ? self.keyOpacities[key] : nil;
    if (![value isKindOfClass:NSNumber.class] || !isfinite(value.doubleValue)) return 1.0;
    return MAX(0.0, MIN(1.0, value.doubleValue));
}

- (void)setOpacity:(CGFloat)opacity forKey:(NSString *)key {
    if (key.length == 0) return;
    CGFloat value = MAX(0.0, MIN(1.0, opacity));
    if (value >= 0.9995) [self.keyOpacities removeObjectForKey:key];
    else self.keyOpacities[key] = @(value);
}

- (void)setCombination:(nullable NSArray<NSString *> *)keys forKey:(NSString *)key {
    if (key.length == 0) return;
    if (keys.count == 0) [self.combinations removeObjectForKey:key];
    else self.combinations[key] = [keys subarrayWithRange:NSMakeRange(0, MIN(keys.count, (NSUInteger)4))];
    [self save];
}

- (nullable NSString *)canvasLabelForKey:(NSString *)key {
    return key.length ? self.labels[key] : nil;
}

- (void)setCanvasLabel:(NSString *)label forKey:(NSString *)key {
    if (key.length == 0) return;
    NSString *text = [label stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (text.length == 0) [self.labels removeObjectForKey:key];
    else self.labels[key] = [text substringToIndex:MIN(text.length, (NSUInteger)12)];
    [self save];
}

/// Where the menu pointer's button (0 L, 1 R) sits for one controller; the
/// engine's own default when the player has not arranged it.
- (CGPoint)menuButtonCentre:(NSInteger)index controller:(NSString *)controller {
    NSDictionary *pair = self.menuButtons[controller ?: @"touchpad"];
    NSArray *point = [pair[index == 0 ? @"l" : @"r"] isKindOfClass:NSArray.class]
        ? pair[index == 0 ? @"l" : @"r"] : nil;
    if (point.count == 2) {
        return CGPointMake([point[0] doubleValue], [point[1] doubleValue]);
    }
    if (![controller isEqualToString:@"keypad"]) {
        return index == 0 ? CGPointMake(0.88, 0.42) : CGPointMake(0.95, 0.42);
    }
    return NCLRDefaultMenuCenter(index, [self menuButtonScaleForController:controller]);
}

- (void)setMenuButtonCentre:(CGPoint)centre index:(NSInteger)index controller:(NSString *)controller {
    NSString *name = controller ?: @"touchpad";
    NSMutableDictionary *pair = [self.menuButtons[name] isKindOfClass:NSMutableDictionary.class]
        ? self.menuButtons[name] : [NSMutableDictionary dictionary];
    pair[index == 0 ? @"l" : @"r"] = @[@(centre.x), @(centre.y)];
    self.menuButtons[name] = pair;
    [self save];
}

/// The size multiplier for the menu pointer's pair, 1.0 when not set.
- (CGFloat)menuButtonScaleForController:(NSString *)controller {
    NSDictionary *pair = self.menuButtons[controller ?: @"touchpad"];
    NSNumber *value = [pair[@"scale"] isKindOfClass:NSNumber.class] ? pair[@"scale"] : nil;
    if (value == nil || !isfinite(value.doubleValue)) return 1.0;
    return MAX(0.5, MIN(2.0, value.doubleValue));
}

- (void)setMenuButtonScale:(CGFloat)scale controller:(NSString *)controller {
    if (!isfinite(scale)) return;
    scale = MAX(0.5, MIN(2.0, scale));
    NSString *name = controller ?: @"touchpad";
    NSMutableDictionary *pair = [self.menuButtons[name] isKindOfClass:NSMutableDictionary.class]
        ? self.menuButtons[name] : [NSMutableDictionary dictionary];
    pair[@"scale"] = @(scale);
    self.menuButtons[name] = pair;
    [self save];
}
@end

#pragma mark - Store

static NSString *const kNCLRJavaNativeServerID = @"nclr.java-native-server";
static NSString *const kNCLRJava26 = @"nclr.java-native-server.26.3";
static NSString *const kNCLRJava1211 = @"nclr.java-native-server.1.21.1";

static NSString *NCLRLegacyJavaProfileForIdentifier(NSString *identifier) {
    if ([identifier isEqualToString:kNCLRJava26]) return @"26.3";
    if ([identifier isEqualToString:kNCLRJava1211]) return @"1.21.1";
    return nil;
}

static NSString *NCLRJavaRoot(void) {
    return [NCLRInstanceHome() stringByAppendingPathComponent:@"mods-java"];
}

// A catalog entry must name exactly one ordinary child of Documents/version.
static BOOL NCLRValidInstanceFolder(NSString *name) {
    return name.length && ![name hasPrefix:@"."] && ![name containsString:@"/"] &&
        ![name containsString:@":"] && [name rangeOfCharacterFromSet:NSCharacterSet.controlCharacterSet].location == NSNotFound &&
        [name lengthOfBytesUsingEncoding:NSUTF8StringEncoding] <= 240;
}

static BOOL NCLRRealDirectory(NSString *path) {
    return [[NSFileManager.defaultManager attributesOfItemAtPath:path error:nil][NSFileType] isEqual:NSFileTypeDirectory];
}

@interface NCLRStore : NSObject
@property (nonatomic, strong) NSMutableSet<NSString *> *importedProfiles;
@property (nonatomic, strong) NSMutableArray<NCLRVersion *> *versions;
@property (nonatomic, strong) NSMutableArray<NCLRMod *> *mods;
@property (nonatomic, copy) NSString *selectedVersion;
@property (nonatomic, copy) NSString *clientId;
+ (instancetype)shared;
- (BOOL)save;
- (BOOL)installInstancePack:(NSDictionary *)info stagedAt:(NSString *)stage;
- (NCLRVersion *)selected;
- (NSString *)javaNativeProfile;
- (BOOL)javaNativeServer;
- (void)installBuiltInVersions;
- (void)selectVersion:(NCLRVersion *)version;
- (NCLRVersion *)addVersionNamed:(NSString *)name profile:(NSString *)profile
            sharedResources:(BOOL)sharedResources sharedKeymap:(BOOL)sharedKeymap sharedGameSettings:(BOOL)sharedGameSettings icon:(UIImage *)icon menu:(NSDictionary *)menu;
- (BOOL)updateVersion:(NCLRVersion *)version name:(NSString *)name profile:(NSString *)profile
     sharedResources:(BOOL)sharedResources sharedKeymap:(BOOL)sharedKeymap sharedGameSettings:(BOOL)sharedGameSettings icon:(UIImage *)icon menu:(NSDictionary *)menu;
- (BOOL)ownsInstanceDirectory:(NCLRVersion *)version;
- (BOOL)deleteVersion:(NCLRVersion *)version;
- (void)moveVersionFrom:(NSUInteger)from to:(NSUInteger)to;
- (void)reloadMods;
- (void)prepareEnabledWasm;
- (void)migrateLegacyMods;
- (NSString *)importModAtURL:(NSURL *)url error:(NSString **)error;
- (NSArray<NSString *> *)deleteMods:(NSArray<NCLRMod *> *)selected;
- (void)setMod:(NCLRMod *)mod enabled:(BOOL)enabled;
- (NSString *)versionsDirectory;
- (NSString *)instanceDirectory;
- (NSString *)resourceDirectoryNamed:(NSString *)name;
- (NSString *)resourceHome;
- (NSString *)modsDirectory;
- (void)syncActiveInstanceHome;
- (BOOL)prepareRuntimeLinks;
- (BOOL)prepareGameSettings;
- (BOOL)prepareDirectoryForVersion:(NCLRVersion *)version;
- (BOOL)captureSharedSettings;
- (BOOL)finishSharedGameSettings;
- (NSString *)safeInstanceIdentifier:(NSString *)name;
- (void)migrateFabricIfNeeded:(NCLRVersion *)version;
- (void)syncJavaNativeProfile;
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
        NSURL *parent = [NSFileManager.defaultManager URLsForDirectory:NSCachesDirectory
                                                           inDomains:NSUserDomainMask].firstObject;
        NSString *root = [parent.path stringByAppendingPathComponent:@"NCLR-WASM"];
        BOOL cold = NO;
        if (root.length && horizon_ios_wasm_cache_root(root.fileSystemRepresentation)) {
            NCLRWasmJobs = [NSMutableArray array];
            cold = ![NSFileManager.defaultManager fileExistsAtPath:root] ||
                [NSUserDefaults.standardUserDefaults boolForKey:NCLRWasmInterrupted];
            [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(installedWasm:)
                                                       name:@"NCLRInstalledMod" object:nil];
        }
        [self load];
        // Avoid re-entering +shared via a progress observer during dispatch_once.
        if (cold) dispatch_async(dispatch_get_main_queue(), ^{
            [self prepareEnabledWasm];
            if (!NCLRWasmBusy()) [NSUserDefaults.standardUserDefaults removeObjectForKey:NCLRWasmInterrupted];
        });
    }
    return self;
}

- (NSString *)versionsDirectory {
    NSString *path = [NCLRDocuments() stringByAppendingPathComponent:@"version"];
    NCLRCreateDirectory(path);
    return path;
}

- (NSString *)instanceDirectory {
    NSString *path = [self.versionsDirectory stringByAppendingPathComponent:self.selected.identifier ?: @"Native26.3"];
    NCLRCreateDirectory(path);
    return path;
}

- (NSString *)resourceHome {
    return self.selected.useSharedResources ? NCLRDocuments() : [self instanceDirectory];
}

- (NSString *)resourceDirectoryNamed:(NSString *)name {
    NSString *path = [[self resourceHome] stringByAppendingPathComponent:name ?: @""];
    NCLRCreateDirectory(path);
    return path;
}

- (NSString *)modsDirectory {
    // Mods are always scoped to the selected instance. The engine reads this
    // directory as its normal `horizon-mods` folder.
    NSString *path = [[self instanceDirectory] stringByAppendingPathComponent:@"horizon-mods"];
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
    if (![json isKindOfClass:NSDictionary.class]) json = @{};
    BOOL oldCatalog = ![json[@"instanceSchema"] boolValue];
    NSArray *entries = [json[@"versions"] isKindOfClass:NSArray.class] ? json[@"versions"] : @[];
    self.importedProfiles = [NSMutableSet setWithArray:[json[@"importedProfiles"] isKindOfClass:NSArray.class]
        ? json[@"importedProfiles"] : @[]];
    NSString *selected = NCLRString(json[@"selectedVersion"]);
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *previous = [NCLRDocuments() stringByAppendingPathComponent:@"versions"];
    for (NSDictionary *item in entries) {
        if (![item isKindOfClass:NSDictionary.class]) continue;
        NCLRVersion *saved = [NCLRVersion fromDictionary:item];
        NSString *old = saved.identifier;
        if (!NCLRValidInstanceFolder(old) || (oldCatalog && [old isEqual:kNCLRJavaNativeServerID])) continue;
        NSString *profile = oldCatalog ? NCLRLegacyJavaProfileForIdentifier(old) : nil;
        if (profile) {
            saved.name = [@"Fabric" stringByAppendingString:profile];
            saved.gameVersion = profile;
            saved.loader = @"Fabric";
        } else if (oldCatalog && [old isEqual:@"26.3"]) {
            saved.name = @"Native26.3";
            saved.loader = @"Native";
            saved.gameVersion = @"26.3";
        }
        if (oldCatalog) {
            BOOL fabric = [saved.loader.lowercaseString hasPrefix:@"fabric"];
            saved.loader = fabric ? @"Fabric" : @"Native";
            if (!fabric || ![saved.gameVersion isEqual:@"1.21.1"]) saved.gameVersion = @"26.3";
            saved.installed = YES;
            saved.identifier = [self safeInstanceIdentifier:NCLRValidInstanceFolder(saved.name) ? saved.name : old];
            NSString *prior = [previous stringByAppendingPathComponent:old];
            if (NCLRRealDirectory(previous) && NCLRRealDirectory(prior)) {
                [files copyItemAtPath:prior toPath:[self.versionsDirectory stringByAppendingPathComponent:saved.identifier] error:nil];
            }
        }
        NSString *path = [self.versionsDirectory stringByAppendingPathComponent:saved.identifier];
        if ([files destinationOfSymbolicLinkAtPath:path error:nil] ||
            [self.versions indexOfObjectPassingTest:^BOOL(NCLRVersion *other, NSUInteger idx, BOOL *stop) {
                return [other.identifier caseInsensitiveCompare:saved.identifier] == NSOrderedSame;
            }] != NSNotFound) continue;
        [self.versions addObject:saved];
        if ([selected isEqual:old]) self.selectedVersion = saved.identifier;
    }
    if (oldCatalog || !self.versions.count) [self installBuiltInVersions];
    if (oldCatalog) {
        for (NCLRVersion *v in self.versions) [self prepareDirectoryForVersion:v];
        [self migrateLegacyMods];
    }
    self.selectedVersion = self.selected.identifier;
    [self syncActiveInstanceHome];
    [self syncJavaNativeProfile];
    [self captureSharedSettings];
    [self migrateFabricIfNeeded:self.selected];
    [self save];
    [self reloadMods];
}

- (void)installBuiltInVersions {
    NCLRVersion *native = nil;
    for (NCLRVersion *item in self.versions) {
        if ([item.name isEqual:@"Native26.3"] && !item.javaProfile) { native = item; break; }
    }
    if (!native) {
        native = [NCLRVersion fromDictionary:@{@"identifier":[self safeInstanceIdentifier:@"Native26.3"],
            @"name":@"Native26.3", @"gameVersion":@"26.3", @"loader":@"Native", @"installed":@YES}];
        [self.versions insertObject:native atIndex:0];
    }
    if (!self.selectedVersion.length) self.selectedVersion = native.identifier;
    [self syncActiveInstanceHome];
    [self syncJavaNativeProfile];
}

- (BOOL)save {
    NSMutableArray *items = [NSMutableArray array];
    for (NCLRVersion *version in self.versions) [items addObject:[version dictionary]];
    NSDictionary *json = @{
        @"instanceSchema": @1, @"importedProfiles": self.importedProfiles.allObjects ?: @[],
        @"versions" : items,
        @"selectedVersion" : self.selectedVersion ?: @"",
    };
    NSData *data = [NSJSONSerialization dataWithJSONObject:json options:NSJSONWritingPrettyPrinted error:nil];
    if (![data writeToFile:self.configPath atomically:YES]) return NO;
    [[NSUserDefaults standardUserDefaults] setObject:self.clientId ?: @"" forKey:kNCLRClientKey];
    return YES;
}

- (NCLRVersion *)selected {
    for (NCLRVersion *version in self.versions) {
        if ([version.identifier isEqualToString:self.selectedVersion]) {
            return version;
        }
    }
    return self.versions.firstObject;
}

- (NSString *)javaNativeProfile {
    return self.selected.javaProfile;
}

- (BOOL)javaNativeServer {
    return self.javaNativeProfile != nil;
}

- (void)syncJavaNativeProfile {
    horizon_ios_set_java_native_profile(self.javaNativeProfile.UTF8String);
}

- (void)syncActiveInstanceHome {
    NCLRVersion *version = self.selected;
    if (!version) return;
    NCLRActiveInstanceHome = self.instanceDirectory;
    NCLRActiveInstanceConfigHome = version.useSharedKeymap ? NCLRDocuments() : NCLRActiveInstanceHome;
    if (![self prepareRuntimeLinks]) return;
    [NCLRKeymap.shared load];
    if (!version.useSharedKeymap) {
        // Determine the initial input mode before materialising a factory keypad.
        (void)NCLRActiveTouchController();
        if (![NSFileManager.defaultManager fileExistsAtPath:NCLRKeypadPath()]) [NCLRKeymap.shared save];
        if (![NSFileManager.defaultManager fileExistsAtPath:NCLRTouchpadPath()]) {
            [NCLRReadTouchpadProfile() saveWithError:nil];
        }
    }
}

// Only link known entries inside our container. A private copy is never promoted
// into Documents. Relative links survive an iOS container UUID change.
- (BOOL)prepareDirectoryForVersion:(NCLRVersion *)version {
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *base = self.versionsDirectory;
    if (!NCLRValidInstanceFolder(version.identifier) || !NCLRRealDirectory(base)) return NO;
    NSString *home = [base stringByAppendingPathComponent:version.identifier];
    if (![files createDirectoryAtPath:home withIntermediateDirectories:YES attributes:nil error:nil] ||
        !NCLRRealDirectory(home)) return NO;
    NSString *marker = [home stringByAppendingPathComponent:@".nclr-instance-id"];
    if ([files destinationOfSymbolicLinkAtPath:marker error:nil]) return NO;
    NSString *owner = [NSString stringWithContentsOfFile:marker encoding:NSUTF8StringEncoding error:nil];
    if (owner ? ![owner isEqual:version.storageID] : [files fileExistsAtPath:marker] ||
        ![version.storageID writeToFile:marker atomically:YES encoding:NSUTF8StringEncoding error:nil]) return NO;
    NSMutableArray *folders = [NSMutableArray arrayWithObject:@"horizon-mods"];
    if (version.javaProfile) {
        [folders addObject:@"mods-java"];
        [folders addObject:[@"mods-java" stringByAppendingPathComponent:version.javaProfile]];
    }
    for (NSString *name in folders) {
        NSString *path = [home stringByAppendingPathComponent:name];
        NCLRCreateDirectory(path);
        if (!NCLRRealDirectory(path)) return NO;
    }
    NSArray *packs = @[@"resourcepacks", @"shaderpacks"];
    NSArray *controls = @[@"keymap.json", @"touchpad.json", @"touch-controller.txt",
                          @"touchpad-backgrounds", @"touch-overrides.json", @"touch-preset.json"];
    for (NSString *name in [packs arrayByAddingObjectsFromArray:controls]) {
        BOOL pack = [packs containsObject:name];
        BOOL share = pack ? version.useSharedResources : version.useSharedKeymap;
        BOOL folder = pack || [name isEqual:@"touchpad-backgrounds"];
        NSString *entry = [home stringByAppendingPathComponent:name];
        NSString *saved = [entry stringByAppendingString:@".instance-private"];
        NSString *shared = [NCLRDocuments() stringByAppendingPathComponent:name];
        NSString *relative = [@"../.." stringByAppendingPathComponent:name];
        NSString *link = [files destinationOfSymbolicLinkAtPath:entry error:nil];
        if (link && (!share || ![link isEqual:relative])) {
            if (![files removeItemAtPath:entry error:nil]) return NO;
            link = nil;
        }
        if ([files destinationOfSymbolicLinkAtPath:saved error:nil]) return NO;
        if (share) {
            if ([files destinationOfSymbolicLinkAtPath:shared error:nil]) return NO;
            if (folder) {
                NCLRCreateDirectory(shared);
                if (!NCLRRealDirectory(shared)) return NO;
            }
            if (link) continue;
            if ([files fileExistsAtPath:entry] && ![files moveItemAtPath:entry toPath:saved error:nil]) return NO;
            if (![files createSymbolicLinkAtPath:entry withDestinationPath:relative error:nil]) return NO;
        } else {
            if (![files fileExistsAtPath:entry] && [files fileExistsAtPath:saved] &&
                ![files moveItemAtPath:saved toPath:entry error:nil]) return NO;
            if (folder) {
                NCLRCreateDirectory(entry);
                if (!NCLRRealDirectory(entry)) return NO;
            }
        }
    }
    return YES;
}

- (BOOL)prepareRuntimeLinks {
    return [self prepareDirectoryForVersion:self.selected];
}

// Settings::save also writes the mod inventory. Keep that, worlds, credentials,
// downloads and the launcher's touch profiles outside this explicit file list.
// servers.dat is replaced by rename, so a symbolic link would stop sharing it.
static NSArray<NSString *> *NCLRGameSettingsFiles(void) {
    return @[@"options.txt", @"horizon-graphics.txt", @"horizon-extras.txt", @"horizon-controller.txt",
             @"horizon-touch.json", @"servers.dat", @"horizon_official_server.txt", @"horizon_partner_servers.txt"];
}

static NSDictionary *NCLRReadGameSettings(NSString *directory) {
    NSFileManager *files = NSFileManager.defaultManager;
    NSMutableDictionary *snapshot = [NSMutableDictionary dictionary];
    for (NSString *name in NCLRGameSettingsFiles()) {
        NSString *path = [directory stringByAppendingPathComponent:name];
        NSError *error = nil;
        NSDictionary *attributes = [files attributesOfItemAtPath:path error:&error];
        if (!attributes && [error.domain isEqual:NSCocoaErrorDomain] &&
            (error.code == NSFileReadNoSuchFileError || error.code == NSFileNoSuchFileError)) continue;
        if (![attributes[NSFileType] isEqual:NSFileTypeRegular]) return nil;
        NSData *data = [NSData dataWithContentsOfFile:path];
        if (!data) return nil;
        snapshot[name] = data;
    }
    return snapshot;
}

static BOOL NCLRApplyGameSettings(NSDictionary *snapshot, NSString *directory) {
    if (![snapshot isKindOfClass:NSDictionary.class]) return NO;
    NSDictionary *before = NCLRReadGameSettings(directory);
    if (!before) return NO;
    for (NSString *name in NCLRGameSettingsFiles()) {
        if (snapshot[name] && ![snapshot[name] isKindOfClass:NSData.class]) return NO;
    }
    for (NSString *name in NCLRGameSettingsFiles()) {
        NSData *data = snapshot[name];
        if (data == before[name] || [data isEqual:before[name]]) continue;
        NSString *path = [directory stringByAppendingPathComponent:name];
        if (data ? ![data writeToFile:path options:NSDataWritingAtomic error:nil]
                 : ![NSFileManager.defaultManager removeItemAtPath:path error:nil]) return NO;
    }
    return YES;
}

static NSString *NCLRGameSettingsJournal(void) {
    return [NCLRDocuments() stringByAppendingPathComponent:@".nclr-game-settings-session.plist"];
}

// Keep the exact private files, including absent files. Record the outgoing
// data before restoring private files, so an interrupted return is retryable.
- (BOOL)finishSharedGameSettings {
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *path = NCLRGameSettingsJournal();
    if ([files destinationOfSymbolicLinkAtPath:path error:nil]) return NO;
    if (![files fileExistsAtPath:path]) return YES;
    NSMutableDictionary *session = [NSMutableDictionary dictionaryWithContentsOfFile:path];
    if (![session[@"owner"] isKindOfClass:NSString.class] ||
        ![session[@"active"] isKindOfClass:NSNumber.class]) return NO;
    for (NCLRVersion *version in self.versions) {
        if (![version.storageID isEqual:session[@"owner"]]) continue;
        if (![self ownsInstanceDirectory:version] || ![session[@"private"] isKindOfClass:NSDictionary.class]) return NO;
        NSString *home = [self.versionsDirectory stringByAppendingPathComponent:version.identifier];
        if ([session[@"active"] boolValue]) {
            if (!session[@"outgoing"]) {
                NSDictionary *outgoing = NCLRReadGameSettings(home);
                if (!outgoing) return NO;
                session[@"outgoing"] = outgoing;
                if (![session writeToFile:path atomically:YES]) return NO;
            }
            if (!NCLRApplyGameSettings(session[@"outgoing"], NCLRDocuments())) return NO;
            [NSUserDefaults.standardUserDefaults setBool:YES forKey:@"NCLRSharedGameSettingsInitialized"];
        }
        if (!NCLRApplyGameSettings(session[@"private"], home)) return NO;
        return [files removeItemAtPath:path error:nil];
    }
    return NO;
}

- (BOOL)beginSharedGameSettings {
    NSString *home = self.instanceDirectory;
    NSDictionary *local = NCLRReadGameSettings(home);
    NSDictionary *shared = NCLRReadGameSettings(NCLRDocuments());
    if (!local || !shared || ![self ownsInstanceDirectory:self.selected]) return NO;
    NSMutableDictionary *initial = [shared mutableCopy];
    if (![NSUserDefaults.standardUserDefaults boolForKey:@"NCLRSharedGameSettingsInitialized"]) {
        // On upgrade, the shared files may contain only the former pack fields.
        // Fill missing settings from the first participating instance once.
        for (NSString *name in local) {
            if (!shared[name]) {
                initial[name] = local[name];
            } else if ([name isEqual:@"options.txt"] || [name isEqual:@"horizon-graphics.txt"]) {
                NSString *text = [[NSString alloc] initWithData:shared[name] encoding:NSUTF8StringEncoding];
                if (!text) return NO;
                NSArray *packKeys = @[@"resourcePacks", @"incompatibleResourcePacks", @"pickedShaderPack"];
                BOOL onlyPacks = YES;
                for (NSString *line in [text componentsSeparatedByCharactersInSet:NSCharacterSet.newlineCharacterSet]) {
                    if (line.length && ![packKeys containsObject:[line componentsSeparatedByString:@":"].firstObject]) {
                        onlyPacks = NO;
                        break;
                    }
                }
                if (onlyPacks) {
                    NSString *own = [[NSString alloc] initWithData:local[name] encoding:NSUTF8StringEncoding];
                    if (!own) return NO;
                    NSMutableString *merged = [NSMutableString string];
                    for (NSString *line in [own componentsSeparatedByString:@"\n"]) {
                        if (line.length && ![packKeys containsObject:[line componentsSeparatedByString:@":"].firstObject])
                            [merged appendFormat:@"%@\n", line];
                    }
                    [merged appendString:text];
                    initial[name] = [merged dataUsingEncoding:NSUTF8StringEncoding];
                }
            }
        }
    }
    NSString *path = NCLRGameSettingsJournal();
    NSMutableDictionary *session = [@{@"owner": self.selected.storageID, @"private": local, @"active": @NO} mutableCopy];
    if (![session writeToFile:path atomically:YES]) return NO;
    session[@"active"] = @YES;
    if (!NCLRApplyGameSettings(initial, home) || ![session writeToFile:path atomically:YES]) {
        [self finishSharedGameSettings];
        return NO;
    }
    return YES;
}

// The engine serializes pack selections alongside unrelated controls and video
// options. Merge only the pack lines, including an empty selection.
static BOOL NCLRMergePackLines(NSString *from, NSString *to, NSArray<NSString *> *keys) {
    NSFileManager *files = NSFileManager.defaultManager;
    if ([files destinationOfSymbolicLinkAtPath:from error:nil] ||
        [files destinationOfSymbolicLinkAtPath:to error:nil]) return NO;
    NSString *input = [NSString stringWithContentsOfFile:from encoding:NSUTF8StringEncoding error:nil];
    NSString *output = [NSString stringWithContentsOfFile:to encoding:NSUTF8StringEncoding error:nil];
    if ((!input && [files fileExistsAtPath:from]) || (!output && [files fileExistsAtPath:to])) return NO;
    NSMutableArray *result = [NSMutableArray array];
    for (NSString *line in [output componentsSeparatedByString:@"\n"]) {
        if (![keys containsObject:[line componentsSeparatedByString:@":"].firstObject]) [result addObject:line];
    }
    if ([result.lastObject isEqual:@""]) [result removeLastObject];
    for (NSString *line in [input componentsSeparatedByString:@"\n"]) {
        if ([keys containsObject:[line componentsSeparatedByString:@":"].firstObject]) [result addObject:line];
    }
    NSString *text = result.count ? [[result componentsJoinedByString:@"\n"] stringByAppendingString:@"\n"] : @"";
    return [text isEqual:(output ?: @"")] || [text writeToFile:to atomically:YES encoding:NSUTF8StringEncoding error:nil];
}

- (BOOL)syncPackSettings:(NCLRVersion *)version launching:(BOOL)launching {
    if (!version.useSharedResources) return YES;
    NSString *home = [self.versionsDirectory stringByAppendingPathComponent:version.identifier];
    if (!NCLRRealDirectory(home)) return NO;
    NSDictionary *fields = @{@"options.txt": @[@"resourcePacks", @"incompatibleResourcePacks"],
                             @"horizon-graphics.txt": @[@"pickedShaderPack"]};
    for (NSString *name in fields) {
        NSString *local = [home stringByAppendingPathComponent:name];
        NSString *shared = [NCLRDocuments() stringByAppendingPathComponent:name];
        NSString *saved = [local stringByAppendingString:@".pack-settings"];
        if (launching) {
            if (!NCLRMergePackLines(local, saved, fields[name]) ||
                !NCLRMergePackLines(shared, local, fields[name])) return NO;
        } else if (!NCLRMergePackLines(local, shared, fields[name]) ||
                   !NCLRMergePackLines(saved, local, fields[name])) return NO;
    }
    return YES;
}

- (BOOL)captureSharedSettings {
    if (![self finishSharedGameSettings]) return NO;
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    NSString *owner = [defaults stringForKey:@"NCLRRunningSharedPacks"];
    if (!owner) return YES;
    for (NCLRVersion *version in self.versions) {
        if ([version.storageID isEqual:owner] && ![self syncPackSettings:version launching:NO]) return NO;
    }
    [defaults removeObjectForKey:@"NCLRRunningSharedPacks"];
    return YES;
}

- (BOOL)prepareGameSettings {
    if (![self captureSharedSettings] || ![self prepareRuntimeLinks]) return NO;
    // A full session already carries the enabled pack list and shader pick.
    // Resource folders and launcher input profiles still follow their own switches.
    if (self.selected.useSharedGameSettings) return [self beginSharedGameSettings];
    if (!self.selected.useSharedResources) return YES;
    if (![self syncPackSettings:self.selected launching:YES]) return NO;
    [NSUserDefaults.standardUserDefaults setObject:self.selected.storageID forKey:@"NCLRRunningSharedPacks"];
    return YES;
}

- (void)selectVersion:(NCLRVersion *)version {
    if (![self.versions containsObject:version]) return;
    self.selectedVersion = version.identifier;
    [self syncActiveInstanceHome];
    [self syncJavaNativeProfile];
    [self migrateFabricIfNeeded:version];
    [self reloadMods];
    [self prepareEnabledWasm];
    [self save];
}

- (NSString *)safeInstanceIdentifier:(NSString *)name {
    if (!NCLRValidInstanceFolder(name)) return nil;
    NSString *candidate = name;
    for (NSUInteger suffix = 2; ; suffix++) {
        NSString *path = [self.versionsDirectory stringByAppendingPathComponent:candidate];
        if (![NSFileManager.defaultManager attributesOfItemAtPath:path error:nil] &&
            [self.versions indexOfObjectPassingTest:^BOOL(NCLRVersion *item, NSUInteger idx, BOOL *stop) {
                return [item.identifier caseInsensitiveCompare:candidate] == NSOrderedSame;
            }] == NSNotFound) return candidate;
        candidate = [NSString stringWithFormat:@"%@ (%lu)", name, (unsigned long)suffix];
        if (!NCLRValidInstanceFolder(candidate)) return nil;
    }
}

- (NCLRVersion *)addVersionNamed:(NSString *)name profile:(NSString *)profile
                 sharedResources:(BOOL)sharedResources sharedKeymap:(BOOL)sharedKeymap sharedGameSettings:(BOOL)sharedGameSettings icon:(UIImage *)icon menu:(NSDictionary *)menu {
    NCLRVersion *version = [NCLRVersion new];
    version.storageID = NSUUID.UUID.UUIDString;
    if (![self updateVersion:version name:name profile:profile sharedResources:sharedResources
                sharedKeymap:sharedKeymap sharedGameSettings:sharedGameSettings icon:icon menu:menu]) return nil;
    [self.versions addObject:version];
    [self selectVersion:version];
    return version;
}

static void NCLRSetInstanceProfile(NCLRVersion *version, NSString *profile) {
    version.gameVersion = [profile isEqual:@"fabric1.21.1"] ? @"1.21.1" : @"26.3";
    version.loader = [profile hasPrefix:@"fabric"] ? @"Fabric" : @"Native";
    version.installed = YES;
}

// Commit only a complete instance. Use fresh, private settings and a new
// storage ID even if this pack came from another instance on this device.
- (BOOL)installInstancePack:(NSDictionary *)info stagedAt:(NSString *)stage {
    NSString *name = [info[@"name"] stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (!NCLRValidInstanceFolder(name)) name = @"导入实例";
    if (!NCLRRealDirectory(stage) || !NCLRRealDirectory(self.versionsDirectory)) return NO;
    NCLRVersion *version = [NCLRVersion new];
    version.identifier = [self safeInstanceIdentifier:name] ?: [self safeInstanceIdentifier:@"导入实例"];
    if (!version.identifier) return NO;
    version.name = version.identifier;
    version.storageID = NSUUID.UUID.UUIDString;
    version.importedPack = YES;
    NCLRSetInstanceProfile(version, info[@"profile"]);
    NSString *home = [self.versionsDirectory stringByAppendingPathComponent:version.identifier];
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *marker = [stage stringByAppendingPathComponent:@".nclr-instance-id"];
    if (![version.storageID writeToFile:marker atomically:YES encoding:NSUTF8StringEncoding error:nil] ||
        ![files moveItemAtPath:stage toPath:home error:nil]) return NO;
    if ([self prepareDirectoryForVersion:version]) {
        NSString *previous = self.selectedVersion;
        [self.versions addObject:version];
        self.selectedVersion = version.identifier;
        if ([self save]) {
            [self syncActiveInstanceHome];
            [self syncJavaNativeProfile];
            [self reloadMods];
            [self prepareEnabledWasm];
            return YES;
        }
        self.selectedVersion = previous;
        [self.versions removeObject:version];
    }
    if ([self ownsInstanceDirectory:version]) [files removeItemAtPath:home error:nil];
    return NO;
}

- (BOOL)updateVersion:(NCLRVersion *)version name:(NSString *)name profile:(NSString *)profile
     sharedResources:(BOOL)sharedResources sharedKeymap:(BOOL)sharedKeymap sharedGameSettings:(BOOL)sharedGameSettings icon:(UIImage *)icon menu:(NSDictionary *)menu {
    if (!version || !NCLRValidInstanceFolder(name) ||
        ![@[@"native26.3", @"fabric26.3", @"fabric1.21.1"] containsObject:profile]) return NO;
    BOOL editing = [self.versions containsObject:version];
    NCLRVersion *draft = [NCLRVersion new];
    draft.identifier = [name isEqual:version.name] ? version.identifier : [self safeInstanceIdentifier:name];
    if (!draft.identifier) return NO;
    draft.storageID = version.storageID;
    draft.name = draft.identifier;
    NCLRSetInstanceProfile(draft, profile);
    draft.useSharedResources = sharedResources;
    draft.useSharedKeymap = sharedKeymap;
    draft.useSharedGameSettings = sharedGameSettings;
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *home = [self.versionsDirectory stringByAppendingPathComponent:draft.identifier];
    NSString *old = editing ? [self.versionsDirectory stringByAppendingPathComponent:version.identifier] : nil;
    BOOL moved = editing && ![old isEqual:home] && [files fileExistsAtPath:old];
    if (moved && (![self ownsInstanceDirectory:version] || ![files moveItemAtPath:old toPath:home error:nil])) return NO;
    if (![self prepareDirectoryForVersion:draft] ||
        (icon && ![UIImagePNGRepresentation(icon) writeToFile:[home stringByAppendingPathComponent:@"icon.png"] atomically:YES]) ||
        ![self ownsInstanceDirectory:draft] || !NCLRCommitGameMenu(home, menu)) {
        if (!editing && [self ownsInstanceDirectory:draft]) [files removeItemAtPath:home error:nil];
        if (moved) [files moveItemAtPath:home toPath:old error:nil];
        if (editing) [self prepareDirectoryForVersion:version];
        return NO;
    }
    BOOL current = editing && [version.identifier isEqual:self.selectedVersion];
    version.identifier = draft.identifier;
    version.name = draft.name;
    version.gameVersion = draft.gameVersion;
    version.loader = draft.loader;
    version.installed = YES;
    version.useSharedResources = sharedResources;
    version.useSharedKeymap = sharedKeymap;
    version.useSharedGameSettings = sharedGameSettings;
    if (current) [self selectVersion:version];
    else if (editing) [self save];
    return YES;
}

- (BOOL)ownsInstanceDirectory:(NCLRVersion *)version {
    if (!NCLRValidInstanceFolder(version.identifier) || !NCLRRealDirectory(self.versionsDirectory)) return NO;
    NSString *path = [self.versionsDirectory stringByAppendingPathComponent:version.identifier];
    NSString *marker = [path stringByAppendingPathComponent:@".nclr-instance-id"];
    return NCLRRealDirectory(path) &&
        ![NSFileManager.defaultManager destinationOfSymbolicLinkAtPath:marker error:nil] &&
        [[NSString stringWithContentsOfFile:marker encoding:NSUTF8StringEncoding error:nil] isEqual:version.storageID];
}

- (BOOL)deleteVersion:(NCLRVersion *)version {
    if ([NSFileManager.defaultManager fileExistsAtPath:NCLRGameSettingsJournal()] ||
        ![self.versions containsObject:version] || self.versions.count <= 1 ||
        !NCLRValidInstanceFolder(version.identifier) || !NCLRRealDirectory(self.versionsDirectory)) return NO;
    NSString *path = [self.versionsDirectory stringByAppendingPathComponent:version.identifier];
    NSFileManager *files = NSFileManager.defaultManager;
    if ([files attributesOfItemAtPath:path error:nil] &&
        (![self ownsInstanceDirectory:version] || ![files removeItemAtPath:path error:nil])) return NO;
    [self.versions removeObject:version];
    if ([self.selectedVersion isEqualToString:version.identifier]) [self selectVersion:self.versions.firstObject];
    else [self save];
    return YES;
}

- (void)moveVersionFrom:(NSUInteger)from to:(NSUInteger)to {
    if (from >= self.versions.count || to >= self.versions.count || from == to) return;
    NCLRVersion *version = self.versions[from];
    [self.versions removeObjectAtIndex:from];
    [self.versions insertObject:version atIndex:to];
    [self save];
}

// Import pre-instance data once. Never read legacy switches during a normal scan.
- (void)migrateLegacyMods {
    NSFileManager *files = NSFileManager.defaultManager;
    NCLRVersion *native = nil;
    for (NCLRVersion *v in self.versions) if (!v.javaProfile && [v.name isEqual:@"Native26.3"]) { native = v; break; }
    if (!native || ![self prepareDirectoryForVersion:native]) return;
    NSString *root = NCLRDocuments();
    NSString *home = [self.versionsDirectory stringByAppendingPathComponent:native.identifier];
    NSString *mods = [home stringByAppendingPathComponent:@"horizon-mods"];
    for (NSString *file in [NCLRGameSettingsFiles() arrayByAddingObject:@"horizon-mods.txt"]) {
        NSString *source = [root stringByAppendingPathComponent:file];
        if ([files fileExistsAtPath:source]) [files copyItemAtPath:source toPath:[home stringByAppendingPathComponent:file] error:nil];
    }
    NSString *saves = [root stringByAppendingPathComponent:@"saves"];
    if (NCLRRealDirectory(saves)) {
        [files createSymbolicLinkAtPath:[home stringByAppendingPathComponent:@"saves"] withDestinationPath:@"../../saves" error:nil];
    }
    NSString *list = [home stringByAppendingPathComponent:@"horizon-mods.txt"];
    NSDictionary *switches = NCLRReadModSwitches(list);
    NSDictionary *defaults = [NSUserDefaults.standardUserDefaults dictionaryForKey:@"NCLRModsEnabled"];
    NSMutableString *text = [[NSString stringWithContentsOfFile:list encoding:NSUTF8StringEncoding error:nil] mutableCopy]
        ?: [NSMutableString string];
    for (NSString *folder in @[@"horizon-mods", @"mods"]) {
        NSString *source = [root stringByAppendingPathComponent:folder];
        if (!NCLRRealDirectory(source)) continue;
        for (NSString *name in [files contentsOfDirectoryAtPath:source error:nil]) {
            if (![name.pathExtension.lowercaseString isEqual:@"hmod"]) continue;
            NSString *file = [source stringByAppendingPathComponent:name];
            NSDictionary *info = NCLRLocalModInfo(file);
            if ([info[@"jarProfile"] boolValue] || [files destinationOfSymbolicLinkAtPath:file error:nil]) continue;
            if (![files copyItemAtPath:file toPath:[mods stringByAppendingPathComponent:name] error:nil]) continue;
            NSString *key = NCLRString(info[@"id"]) ?: name.stringByDeletingPathExtension;
            if (!switches[key] && defaults[name]) [text appendFormat:@"\nmod.%@:%@\n", key, [defaults[name] boolValue] ? @"true" : @"false"];
        }
    }
    if (text.length) [text writeToFile:list atomically:YES encoding:NSUTF8StringEncoding error:nil];
}

- (void)migrateFabricIfNeeded:(NCLRVersion *)version {
    NSString *profile = version.javaProfile;
    if (version.importedPack || !profile || [self.importedProfiles containsObject:profile]) return;
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *root = [NCLRDocuments() stringByAppendingPathComponent:@"mods-java"];
    NSString *source = [root stringByAppendingPathComponent:profile];
    NSString *destination = NCLRModListDirectory();
    if (!NCLRRealDirectory(destination)) return;
    BOOL complete = YES;
    // The old profile may include originals, state tables and semantic choices.
    NSArray *folders = @[source, root, [NCLRDocuments() stringByAppendingPathComponent:@"horizon-mods"],
                         [NCLRDocuments() stringByAppendingPathComponent:@"mods"]];
    for (NSString *folder in folders) {
        if (!NCLRRealDirectory(folder)) continue;
        for (NSString *name in [files contentsOfDirectoryAtPath:folder error:nil]) {
            NSString *path = [folder stringByAppendingPathComponent:name];
            if ([files destinationOfSymbolicLinkAtPath:path error:nil]) continue;
            if (![folder isEqual:source]) {
                if (![name.pathExtension.lowercaseString isEqual:@"hmod"] ||
                    ![NCLRLocalModInfo(path)[@"jarVersion"] isEqual:profile]) continue;
            }
            NSString *target = [destination stringByAppendingPathComponent:name];
            if (![files fileExistsAtPath:target] && ![files copyItemAtPath:path toPath:target error:nil]) complete = NO;
        }
    }
    if (complete) [self.importedProfiles addObject:profile];
}

- (void)installedWasm:(NSNotification *)note {
    NSString *path = NCLRString(note.object);
    if (!path.length) return;
    NCLRQueueWasm(path, NCLRString(NCLRLocalModInfo(path)[@"wasmHash"]));
}

- (void)prepareEnabledWasm {
    for (NCLRMod *mod in self.mods) {
        if (mod.enabled) NCLRQueueWasm(mod.path, mod.wasmHash);
    }
}

- (void)reloadMods {
    [self.mods removeAllObjects];
    NSString *normal = self.modsDirectory;
    NSString *profile = self.javaNativeProfile;
    NSDictionary<NSString *, NSString *> *refusals = NCLRWasmRefusals([self instanceDirectory]);
    NSDictionary *switches = NCLRReadModSwitches(NCLRModSwitchesPath());
    NSMutableArray *folders = [NSMutableArray arrayWithObject:normal];
    if (profile) [folders addObject:NCLRModListDirectory()];
    BOOL original = [profile isEqualToString:@"26.3"];
    if (original) [folders addObject:[[self instanceDirectory] stringByAppendingPathComponent:@"mods-java"]];
    for (NSString *folder in folders) {
        BOOL ordinary = [folder isEqualToString:normal];
        for (NSString *file in [NSFileManager.defaultManager contentsOfDirectoryAtPath:folder error:nil]) {
            if (![file.pathExtension.lowercaseString isEqualToString:@"hmod"]) continue;
            NSString *path = [folder stringByAppendingPathComponent:file];
            NSDictionary *info = NCLRLocalModInfo(path);
            BOOL converted = [info[@"jarProfile"] boolValue];
            if (converted) {
                if (![info[@"jarVersion"] isEqual:profile] || (ordinary && !original)) continue;
            } else if (!ordinary) {
                continue;
            }
            NCLRMod *mod = [[NCLRMod alloc] init];
            mod.name = file;
            mod.path = path;
            NSDictionary *attributes = [NSFileManager.defaultManager attributesOfItemAtPath:path error:nil];
            mod.fileNumber = attributes[NSFileSystemFileNumber];
            mod.modified = attributes.fileModificationDate.timeIntervalSince1970;
            mod.wasmHash = NCLRString(info[@"wasmHash"]);
            mod.size = [attributes[NSFileSize] unsignedLongLongValue];
            mod.jarProfile = converted;
            mod.stateReport = [info[@"stateReport"] boolValue];
            mod.stateDeclaration = [info[@"stateDeclaration"] boolValue];
            mod.identifier = NCLRString(info[@"id"]) ?: file.stringByDeletingPathExtension;
            mod.versionMismatch = [info[@"versionMismatch"] boolValue];
            mod.version = NCLRString(info[@"version"]) ?: @"";
            NSString *side = NCLRString(info[@"side"]);
            mod.side = side.length && [@[@"client", @"both", @"server"] containsObject:side] ? side : @"client";
            mod.loadFailure = refusals[mod.identifier] ?: @"";
            NSNumber *state = switches[mod.identifier];
            mod.enabled = state.boolValue;
            [self.mods addObject:mod];
        }
    }
    [self.mods sortUsingComparator:^NSComparisonResult(NCLRMod *a, NCLRMod *b) {
        NSComparisonResult order = [a.name localizedCaseInsensitiveCompare:b.name];
        return order == NSOrderedSame ? [a.path compare:b.path] : order;
    }];
}

- (NSString *)importFabricJar:(NSURL *)url error:(NSString **)error {
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *folder = NCLRModListDirectory();
    NSString *extension = url.pathExtension.lowercaseString;
    BOOL report = [extension isEqualToString:@"tsv"];
    BOOL declaration = [extension isEqualToString:@"json"];
    NSString *originals = [folder stringByAppendingPathComponent:report ? @"reports" : declaration ? @"declarations" : @"originals"];
    for (NSString *directory in @[NCLRJavaRoot(), folder, originals]) {
        if ([files destinationOfSymbolicLinkAtPath:directory error:NULL]) {
            if (error) *error = @"无法将 JAR 保存到符号链接目录。";
            return nil;
        }
    }
    // Convert the very copy we keep. Neither staging file is visible to mod discovery.
    NSString *temporaryName = [NSUUID.UUID.UUIDString stringByAppendingPathExtension:@"hmod"];
    NSString *temporary = [NSTemporaryDirectory() stringByAppendingPathComponent:temporaryName];
    NSString *jar = [temporary.stringByDeletingPathExtension stringByAppendingPathExtension:report ? @"tsv" : declaration ? @"json" : @"jar"];
    NSError *problem = nil;
    @try {
        BOOL scoped = [url startAccessingSecurityScopedResource];
        NSDictionary *attributes = [files attributesOfItemAtPath:url.path error:&problem];
        BOOL regular = [attributes[NSFileType] isEqual:NSFileTypeRegular];
        // Mirror the converter's limit before allocating space for the copy.
        BOOL oversized = [attributes[NSFileSize] unsignedLongLongValue] > (report ? 2ULL : declaration ? 1ULL : 256ULL) * 1024 * 1024;
        BOOL copied = regular && !oversized && [files copyItemAtURL:url
            toURL:[NSURL fileURLWithPath:jar] error:&problem];
        if (scoped) [url stopAccessingSecurityScopedResource];
        if (!copied) {
            if (error) *error = oversized ? (report ? @"状态表文件不能超过 2 MiB。" : declaration ? @"方块状态声明文件不能超过 1 MiB。" : @"单个 JAR 文件不能超过 256 MiB。")
                                          : (problem.localizedDescription ?: @"无法复制原始 JAR。");
            return nil;
        }
        uint8_t duck = 0;
        NSString *clientJar = [NCLRDocuments() stringByAppendingPathComponent:@".nclr-cache/client.jar"];
        char *failure = horizon_ios_convert_fabric_item_with_client(
            jar.fileSystemRepresentation, temporary.fileSystemRepresentation,
            clientJar.fileSystemRepresentation, &duck);
        if (failure) {
            if (error) *error = [NSString stringWithUTF8String:failure];
            nclr_community_free(failure);
            return nil;
        }
        if (report) {
            NSString *issue = NCLRReportError(temporary, NCLRInstanceHome(), self.javaNativeProfile);
            if (issue) {
                if (error) *error = issue;
                return nil;
            }
        }
        NSDictionary *converted = NCLRLocalModInfo(temporary);
        NSString *identifier = NCLRString(converted[@"id"]);
        if (identifier.length == 0) {
            if (error) *error = @"JAR 未提供有效的 Fabric 模组 ID。";
            return nil;
        }
        NSString *name = [identifier stringByAppendingString:@".hmod"];
        NSString *destination = [folder stringByAppendingPathComponent:name];
        BOOL exists = [files fileExistsAtPath:destination];
        BOOL identical = exists && [files contentsEqualAtPath:temporary andPath:destination];
        if (exists && !identical && !horizon_ios_fabric_codec_upgrade(
                destination.fileSystemRepresentation, temporary.fileSystemRepresentation)) {
            if (error) *error = @"已有同名模组且内容不同，请备份并移走后再导入。";
            return nil;
        }

        // A reimport also fills in missing originals for older installations.
        if (![files createDirectoryAtPath:originals withIntermediateDirectories:YES attributes:nil error:&problem]) {
            if (error) *error = problem.localizedDescription;
            return nil;
        }
        NSString *filename = url.lastPathComponent;
        NSString *archive = [originals stringByAppendingPathComponent:filename];
        NSUInteger suffix = 2;
        while ([files fileExistsAtPath:archive]) {
            if ([[files attributesOfItemAtPath:archive error:nil][NSFileType] isEqual:NSFileTypeRegular] &&
                [files contentsEqualAtPath:jar andPath:archive]) {
                archive = nil; // Already saved. Never remove this file on rollback.
                break;
            }
            archive = [originals stringByAppendingPathComponent:[NSString stringWithFormat:@"%@ (%lu).%@",
                filename.stringByDeletingPathExtension, (unsigned long)suffix++, filename.pathExtension]];
        }
        if (archive && ![files moveItemAtPath:jar toPath:archive error:&problem]) {
            if (error) *error = problem.localizedDescription;
            return nil;
        }
        if (identical) return destination;
        BOOL installed;
        if (exists) {
            NSString *backup = [NSString stringWithFormat:@"%@.%@.bak", name, NSUUID.UUID.UUIDString];
            installed = [files replaceItemAtURL:[NSURL fileURLWithPath:destination]
                                  withItemAtURL:[NSURL fileURLWithPath:temporary]
                                 backupItemName:backup
                                        options:NSFileManagerItemReplacementWithoutDeletingBackupItem
                               resultingItemURL:nil error:&problem];
        } else {
            installed = [files moveItemAtPath:temporary toPath:destination error:&problem];
        }
        if (installed) return destination;
        if (archive) [files removeItemAtPath:archive error:nil];
        if (error) *error = problem.localizedDescription;
        return nil;
    } @finally {
        [files removeItemAtPath:jar error:nil];
        [files removeItemAtPath:temporary error:nil];
    }
}

- (NSString *)importModAtURL:(NSURL *)url error:(NSString **)error {
    NSString *extension = url.pathExtension.lowercaseString;
    BOOL tsvReport = [extension isEqualToString:@"tsv"];
    if (tsvReport && ![self.javaNativeProfile isEqual:@"1.21.1"]) {
        if (error) *error = @"方块状态表需要 Fabric1.21.1 实例。";
        return nil;
    }
    if ([@[@"jar", @"tsv", @"json"] containsObject:extension]) {
        if (!self.javaNativeServer) {
            if (error) *error = @"请先在实例页选择 Fabric 实例。";
            return nil;
        }
        return [self importFabricJar:url error:error];
    }
    if (![url.pathExtension.lowercaseString isEqualToString:@"hmod"]) {
        if (error) *error = self.javaNativeServer
            ? [NSString stringWithFormat:@"请选择 .hmod、支持的 Fabric %@ JAR 或方块状态声明（.json）。", self.javaNativeProfile]
            : @"请选择 .hmod 模组。";
        return nil;
    }
    BOOL scoped = [url startAccessingSecurityScopedResource];
    NSDictionary *info = NCLRLocalModInfo(url.path);
    BOOL converted = [info[@"jarProfile"] boolValue];
    NSString *folder = converted ? NCLRModListDirectory() : self.modsDirectory;
    BOOL report = [info[@"stateReport"] boolValue];
    BOOL declaration = [info[@"stateDeclaration"] boolValue];
    NSString *filename = (report || declaration) ? [info[@"id"] stringByAppendingPathExtension:@"hmod"] : url.lastPathComponent;
    NSString *destination = [folder stringByAppendingPathComponent:filename];
    if (report) {
        NSString *issue = NCLRReportError(url.path, NCLRInstanceHome(), self.javaNativeProfile);
        if (issue) {
            if (scoped) [url stopAccessingSecurityScopedResource];
            if (error) *error = issue;
            return nil;
        }
        // Reuse a previously imported package even if its filename predates canonical naming.
        for (NSString *name in [NSFileManager.defaultManager contentsOfDirectoryAtPath:folder error:nil]) {
            if (![name.pathExtension.lowercaseString isEqual:@"hmod"]) continue;
            NSString *path = [folder stringByAppendingPathComponent:name];
            if ([NCLRLocalModInfo(path)[@"id"] isEqual:info[@"id"]]) {
                destination = path;
                break;
            }
        }
    }
    if (converted && ![info[@"jarVersion"] isEqual:self.javaNativeProfile]) {
        if (scoped) [url stopAccessingSecurityScopedResource];
        if (error) *error = [NSString stringWithFormat:@"请先选择 Fabric%@ 实例。", info[@"jarVersion"]];
        return nil;
    }
    NSFileManager *files = NSFileManager.defaultManager;
    NSError *copyError = nil;
    BOOL ok = [url.path.stringByStandardizingPath isEqualToString:destination.stringByStandardizingPath] ||
              [files contentsEqualAtPath:url.path andPath:destination];
    if (!ok && [files fileExistsAtPath:destination]) {
        if (converted || [NCLRLocalModInfo(destination)[@"jarProfile"] boolValue]) {
            if (scoped) [url stopAccessingSecurityScopedResource];
            if (error) *error = @"已有同名模组且内容不同，请备份并移走后再导入。";
            return nil;
        }
        [files removeItemAtPath:destination error:&copyError];
    }
    if (!ok && !copyError) {
        ok = [files copyItemAtURL:url toURL:[NSURL fileURLWithPath:destination] error:&copyError];
    }
    if (scoped) {
        [url stopAccessingSecurityScopedResource];
    }
    if (!ok && error) {
        *error = copyError.localizedDescription ?: @"无法导入模组";
    }
    return ok ? destination : nil;
}

- (NSArray<NSString *> *)deleteMods:(NSArray<NCLRMod *> *)selected {
    // The sheet holds the exact rows the user confirmed, even if the list is refreshed.
    NSSet *current = [NSSet setWithArray:self.mods];
    NSFileManager *files = NSFileManager.defaultManager;
    NSMutableArray<NSString *> *failures = [NSMutableArray array];
    NSMutableArray<NCLRMod *> *removed = [NSMutableArray array];
    NSMutableSet<NSString *> *identifiers = [NSMutableSet set];
    for (NCLRMod *mod in selected) {
        NSError *problem = nil;
        NSDictionary *attributes = [files attributesOfItemAtPath:mod.path error:&problem];
        if (![current containsObject:mod] || ![attributes[NSFileType] isEqual:NSFileTypeRegular] ||
            ![mod.fileNumber isEqual:attributes[NSFileSystemFileNumber]] ||
            mod.size != [attributes[NSFileSize] unsignedLongLongValue]) {
            [failures addObject:[NSString stringWithFormat:@"%@ · %@", mod.name,
                problem.localizedDescription ?: @"文件或列表已变化，请刷新后重试"]];
            continue;
        }
        if (![files removeItemAtPath:mod.path error:&problem]) {
            [failures addObject:[NSString stringWithFormat:@"%@ · %@", mod.name, problem.localizedDescription]];
            continue;
        }
        NCLRDropPendingWasm(mod.path);
        [removed addObject:mod];
        [identifiers addObject:mod.identifier];
    }
    if (removed.count) {
        [self.mods removeObjectsInArray:removed];
        // An ordinary HMOD and a converted JAR can share an identifier.
        for (NCLRMod *remaining in self.mods) [identifiers removeObject:remaining.identifier];
        if (!NCLRUpdateModSwitches(identifiers, nil, nil)) [failures addObject:@"无法更新模组启用配置"];
    }
    return failures;
}

- (void)setMod:(NCLRMod *)mod enabled:(BOOL)enabled {
    if (![self.mods containsObject:mod]) return;
    NSMutableSet *disable = [NSMutableSet set];
    if (enabled && (mod.stateReport || mod.stateDeclaration)) {
        for (NCLRMod *other in self.mods) {
            if ((other.stateReport || other.stateDeclaration) && ![other.identifier isEqual:mod.identifier]) [disable addObject:other.identifier];
        }
    }
    if (NCLRUpdateModSwitches([NSSet setWithObject:mod.identifier], @(enabled), disable)) {
        mod.enabled = enabled;
        if (enabled) NCLRQueueWasm(mod.path, mod.wasmHash);
        else NCLRDropPendingWasm(mod.path);
        for (NCLRMod *other in self.mods) {
            if ([disable containsObject:other.identifier]) other.enabled = NO;
        }
    }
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
    const unsigned char signature[] = {137, 80, 78, 71, 13, 10, 26, 10};
    if (data.length < sizeof(signature) || memcmp(data.bytes, signature, sizeof(signature)) != 0) return NO;
    UIImage *image = [UIImage imageWithData:data];
    CGImageRef cg = image.CGImage;
    if (!cg) return NO;
    size_t width = CGImageGetWidth(cg);
    size_t height = CGImageGetHeight(cg);
    return width == 64 && (height == 64 || height == 32);
}

static NSDictionary *NCLRWriteImportedSkin(NSData *data, NSString *name, BOOL slim) {
    NSString *file = [NSString stringWithFormat:@"skin-%@.png", NSUUID.UUID.UUIDString.lowercaseString];
    NSDictionary *skin = @{@"id": file, @"file": file, @"name": name ?: @"皮肤",
                           @"variant": slim ? @"slim" : @"classic"};
    return [data writeToFile:NCLRSkinPath(skin) atomically:YES] ? skin : nil;
}

static void NCLRRegisterImportedSkin(NSDictionary *skin, BOOL selectInLibrary) {
    NSMutableDictionary *index = NCLRSkinIndex();
    [index[@"skins"] insertObject:skin atIndex:0];
    if (selectInLibrary) index[@"active"] = skin[@"id"];
    NCLRSaveSkinIndex(index);
}

static UIImage *NCLRSkinHeadImage(UIImage *skin) {
    CGImageRef atlas = skin.CGImage;
    if (!atlas) return nil;
    CGFloat unit = CGImageGetWidth(atlas) / 64.0;
    CGImageRef face = CGImageCreateWithImageInRect(atlas, CGRectMake(8 * unit, 8 * unit, 8 * unit, 8 * unit));
    if (!face) return nil;
    UIImage *base = [UIImage imageWithCGImage:face];
    CGImageRelease(face);
    CGImageRef overlay = CGImageCreateWithImageInRect(atlas, CGRectMake(40 * unit, 8 * unit, 8 * unit, 8 * unit));
    if (!overlay) return base;
    UIImage *hat = [UIImage imageWithCGImage:overlay];
    CGImageRelease(overlay);
    CGSize size = base.size;
    UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat preferredFormat];
    format.scale = 1;
    UIGraphicsImageRenderer *renderer = [[UIGraphicsImageRenderer alloc] initWithSize:size format:format];
    return [renderer imageWithActions:^(UIGraphicsImageRendererContext *context) {
        CGContextSetInterpolationQuality(context.CGContext, kCGInterpolationNone);
        [base drawAtPoint:CGPointZero];
        [hat drawAtPoint:CGPointZero];
    }];
}

static void NCLRSetActiveSkin(NSString *identifier) {
    NSMutableDictionary *index = NCLRSkinIndex();
    index[@"active"] = identifier ?: @"";
    NCLRSaveSkinIndex(index);
}

static NSString *NCLRStoredOfflineTexturePath(NSString *path) {
    NSString *library = [[NCLRDocuments() stringByAppendingPathComponent:@"skins"] stringByAppendingString:@"/"];
    NSString *normalized = path.stringByStandardizingPath;
    return [normalized hasPrefix:library]
        ? [@"../skins/" stringByAppendingString:normalized.lastPathComponent] : path ?: @"";
}

static BOOL NCLRSaveOfflineProfile(NSDictionary *profile, NSString *skinPath, BOOL slim) {
    NSString *file = NCLRString(profile[@"file"]);
    if (file.length == 0) return NO;
    NSString *path = [NCLROfflineDirectory() stringByAppendingPathComponent:file];
    NSData *data = [NSData dataWithContentsOfFile:path];
    id json = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    NSMutableDictionary *account = [json isKindOfClass:NSDictionary.class] ? [json mutableCopy]
        : [@{@"name": profile[@"name"], @"uuid": profile[@"uuid"]} mutableCopy];
    // Renaming a profile keeps its file, UUID and active state.
    account[@"name"] = profile[@"name"];
    account[@"uuid"] = profile[@"uuid"];
    account[@"skin"] = NCLRStoredOfflineTexturePath(skinPath);
    if (profile[@"cape"]) account[@"cape"] = NCLRStoredOfflineTexturePath(NCLRString(profile[@"cape"]));
    account[@"slim"] = @(skinPath.length && slim);
    NSData *out = [NSJSONSerialization dataWithJSONObject:account options:NSJSONWritingPrettyPrinted error:nil];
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

static NSString *const NCLRSelectedAccountKey = @"NCLRSelectedAccount";
static NSString *const NCLRAccountsKey = @"NCLRSavedOnlineAccounts";
static NSString *const NCLRMicrosoftRequiredMessage = @"请先登录拥有 Minecraft: Java Edition 的 Microsoft 账号。";

static NSString *NCLRAccountID(NSString *type, NSString *identifier) {
    return [NSString stringWithFormat:@"%@:%@", type, identifier];
}

static NSDictionary *NCLRSavedOnlineAccounts(void) {
    return [NSUserDefaults.standardUserDefaults dictionaryForKey:NCLRAccountsKey] ?: @{};
}

static void NCLRSetOnlineAccount(NSString *identifier, NSDictionary *profile) {
    NSMutableDictionary *accounts = [NCLRSavedOnlineAccounts() mutableCopy];
    accounts[identifier] = profile;
    [NSUserDefaults.standardUserDefaults setObject:accounts forKey:NCLRAccountsKey];
}

static NSString *NCLRCanonicalUUID(id value) {
    NSString *uuid = [[NCLRString(value) stringByReplacingOccurrencesOfString:@"-" withString:@""] lowercaseString];
    NSCharacterSet *invalid = [[NSCharacterSet characterSetWithCharactersInString:@"0123456789abcdef"] invertedSet];
    return uuid.length == 32 && [uuid rangeOfCharacterFromSet:invalid].location == NSNotFound ? uuid : nil;
}

static NSDictionary *NCLRTypedOfflineAccount(NSDictionary *profile) {
    if (!profile) return nil;
    NSMutableDictionary *account = [profile mutableCopy];
    account[@"type"] = @"offline";
    account[@"key"] = NCLRAccountID(@"offline", profile[@"file"]);
    return account;
}

static void NCLRCommunityRequest(NSString *api, NSString *action, NSDictionary *body,
                                  void (^completion)(NSInteger, NSDictionary *));

typedef void (^NCLRAuthCompletion)(NSString *token, NSString *name, NSString *error);

@interface NCLRAuth : NSObject <ASWebAuthenticationPresentationContextProviding>
+ (instancetype)shared;
- (void)startWithBrowserClientId:(NSString *)clientId
                       presenter:(UIViewController *)presenter
                      completion:(NCLRAuthCompletion)completion;
- (void)startWithClientId:(NSString *)clientId
                presenter:(UIViewController *)presenter
               completion:(NCLRAuthCompletion)completion;
- (void)loadMicrosoftAccount:(NSDictionary *)account;
- (BOOL)removeAccount:(NSDictionary *)account;
- (NSArray<NSDictionary *> *)accounts;
- (NSDictionary *)selectedAccount;
- (BOOL)hasMicrosoftSession;
- (BOOL)canUseAlternativeAccounts;
- (BOOL)canUseOfflineAccounts;
- (void)selectAccount:(NSDictionary *)account;
- (BOOL)storeSession:(NCLRAuthSessionResult *)session refreshToken:(NSString *)refreshToken;
- (void)refreshAccount:(NSDictionary *)account
            completion:(void (^)(NSDictionary *renewedAccount, NSError *error))completion;
- (void)refreshSelectedAccount:(void (^)(NSError *error))completion;
- (void)refreshAppearance:(void (^)(NSDictionary *profile))completion;
- (void)uploadSkinData:(NSData *)png
               variant:(NSString *)variant
                 token:(NSString *)token
            completion:(void (^)(NSString *error))completion;
@property (nonatomic, copy) NSString *token;
@property (nonatomic, copy) NSString *name;
@property (nonatomic, assign) BOOL developerPremium;
@property (nonatomic, copy) NSString *uuid;
@property (nonatomic, strong) ASWebAuthenticationSession *session;
@property (nonatomic, weak) UIViewController *presenter;
@property (nonatomic, strong) SFSafariViewController *authSafari;
@property (nonatomic, copy) void (^progressHandler)(CGFloat fraction, NSString *status);
@property (nonatomic, strong) NSURLSession *authSession;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSArray *> *accountRefreshes;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSNumber *> *accountGenerations;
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
        _token = NCLRReadAccountSecret(kNCLRAccount);
        _name = [NSUserDefaults.standardUserDefaults stringForKey:kNCLRAccountNameKey];
        _uuid = NCLRCanonicalUUID([NSUserDefaults.standardUserDefaults stringForKey:kNCLRAccountUUIDKey]);
        if (_token.length && _uuid && NCLRIsValidPlayerName(_name)) {
            NSString *key = NCLRAccountID(@"msa", _uuid);
            if (!NCLRReadAccountSecret(key)) NCLRWriteAccountSecret(key, _token);
            if (!NCLRSavedOnlineAccounts()[key]) {
                NCLRSetOnlineAccount(key, @{@"key": key, @"type": @"msa", @"uuid": _uuid, @"name": _name});
            }
        }
        [NSFileManager.defaultManager createDirectoryAtPath:NCLROfflineDirectory()
                                 withIntermediateDirectories:YES attributes:nil error:nil];
        (void)NCLRRequiresMicrosoftAccount(NO);
        [NSFileManager.defaultManager removeItemAtPath:
            [NCLRDocuments() stringByAppendingPathComponent:@".nclr-session.json"] error:nil];
        _developerPremium = NO;
        _authSession = [NSURLSession sessionWithConfiguration:NSURLSessionConfiguration.ephemeralSessionConfiguration];
        _accountRefreshes = [NSMutableDictionary dictionary];
        _accountGenerations = [NSMutableDictionary dictionary];
    }
    return self;
}

- (NSArray<NSDictionary *> *)accounts {
    NSArray *online = [NCLRSavedOnlineAccounts().allValues sortedArrayUsingComparator:
        ^NSComparisonResult(NSDictionary *a, NSDictionary *b) {
        NSComparisonResult kind = [a[@"type"] compare:b[@"type"]];
        return kind == NSOrderedSame ? [a[@"name"] localizedStandardCompare:b[@"name"]] : kind;
    }];
    NSMutableArray *accounts = [online mutableCopy];
    for (NSDictionary *profile in NCLROfflineProfiles()) {
        [accounts addObject:NCLRTypedOfflineAccount(profile)];
    }
    return accounts;
}

- (NSDictionary *)selectedAccount {
    NSString *selected = [NSUserDefaults.standardUserDefaults stringForKey:NCLRSelectedAccountKey];
    for (NSDictionary *profile in self.accounts) {
        if ([profile[@"key"] isEqual:selected]) return profile;
    }
    NSDictionary *microsoft = self.uuid ? NCLRSavedOnlineAccounts()[NCLRAccountID(@"msa", self.uuid)] : nil;
    return microsoft ?: NCLRTypedOfflineAccount(NCLRActiveOfflineProfile()) ?: self.accounts.firstObject;
}

- (BOOL)hasMicrosoftSession {
    for (NSDictionary *profile in NCLRSavedOnlineAccounts().allValues) {
        if (![profile[@"type"] isEqual:@"msa"]) continue;
        NSString *token = NCLRReadAccountSecret(profile[@"key"]);
        if (token.length && !NCLRTokenExpired(token)) return YES;
        if (NCLRAuthCanRenewAccount(profile[@"key"])) return YES;
    }
    return NO;
}

- (BOOL)canUseOfflineAccounts {
    return !NCLRRequiresMicrosoftAccount(YES) || self.hasMicrosoftSession;
}

- (BOOL)canUseAlternativeAccounts {
    return !NCLRRequiresMicrosoftAccount(NO) || self.hasMicrosoftSession;
}

- (void)loadMicrosoftAccount:(NSDictionary *)account {
    self.token = account ? NCLRReadAccountSecret(account[@"key"]) : nil;
    self.uuid = account[@"uuid"];
    self.name = account[@"name"];
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    [defaults setObject:self.uuid forKey:kNCLRAccountUUIDKey];
    [defaults setObject:self.name forKey:kNCLRAccountNameKey];
    NCLRWriteAccountSecret(kNCLRAccount, self.token);
}

- (BOOL)storeSession:(NCLRAuthSessionResult *)session refreshToken:(NSString *)refreshToken {
    if (!session || session.uuid.length == 0 || session.playerName.length == 0 ||
        session.accessToken.length == 0) return NO;
    NSString *uuid = session.uuid.lowercaseString;
    NSString *key = NCLRAccountID(@"msa", uuid);
    NSMutableDictionary *profile = [NCLRSavedOnlineAccounts()[key] mutableCopy] ?: [NSMutableDictionary dictionary];
    profile[@"key"] = key;
    profile[@"type"] = @"msa";
    profile[@"uuid"] = uuid;
    profile[@"name"] = session.playerName;
    // Write the Minecraft token first. A failed Keychain update must not
    // leave a refresh credential that the provider has already rotated.
    if (!NCLRWriteAccountSecret(key, session.accessToken)) return NO;
    if (refreshToken.length && !NCLRWriteAccountSecret(NCLRAuthRefreshKey(key), refreshToken)) return NO;
    if (session.microsoftAccessToken.length &&
        !NCLRWriteAccountSecret(NCLRAuthCachedMicrosoftKey(key), session.microsoftAccessToken)) return NO;
    NCLRSetOnlineAccount(key, profile);
    NCLRSaveAppearance(session.profile);
    if ([self.uuid isEqualToString:uuid]) {
        self.token = session.accessToken;
        self.name = session.playerName;
        NCLRWriteAccountSecret(kNCLRAccount, self.token);
        NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
        [defaults setObject:self.uuid forKey:kNCLRAccountUUIDKey];
        [defaults setObject:self.name forKey:kNCLRAccountNameKey];
    }
    return YES;
}

- (NSUInteger)beginAccountRefresh:(NSString *)key {
    @synchronized (self.accountGenerations) {
        NSUInteger generation = self.accountGenerations[key].unsignedIntegerValue + 1;
        self.accountGenerations[key] = @(generation);
        return generation;
    }
}

- (BOOL)isAccountRefreshCurrent:(NSString *)key generation:(NSUInteger)generation {
    @synchronized (self.accountGenerations) {
        return self.accountGenerations[key].unsignedIntegerValue == generation &&
            NCLRSavedOnlineAccounts()[key] != nil;
    }
}

- (BOOL)persistRenewalTokens:(NCLRAuthSessionResult *)result account:(NSDictionary *)account
                  generation:(NSUInteger)generation {
    if (!result) return NO;
    NSString *key = account[@"key"];
    @synchronized (self.accountGenerations) {
        if (![self isAccountRefreshCurrent:key generation:generation]) return NO;
        if (result.refreshToken.length &&
            !NCLRWriteAccountSecret(NCLRAuthRefreshKey(key), result.refreshToken)) return NO;
        if (result.microsoftAccessToken.length &&
            !NCLRWriteAccountSecret(NCLRAuthCachedMicrosoftKey(key), result.microsoftAccessToken)) return NO;
        return YES;
    }
}

- (NSError *)accountChangedError {
    return [NSError errorWithDomain:NCLRAuthSessionErrorDomain code:NCLRAuthSessionErrorAccountChanged
        userInfo:@{NSLocalizedDescriptionKey: @"账号已更改，请重新选择账号。"}];
}

- (NSError *)renewalErrorWithCode:(NCLRAuthSessionErrorCode)code message:(NSString *)message {
    return [NSError errorWithDomain:NCLRAuthSessionErrorDomain code:code
        userInfo:@{NSLocalizedDescriptionKey: message}];
}

- (void)completeRenewalFailure:(NSString *)key generation:(NSUInteger)generation error:(NSError *)error {
    NSArray *waiters;
    @synchronized (self.accountRefreshes) {
        if (![self isAccountRefreshCurrent:key generation:generation]) return;
        waiters = [self.accountRefreshes[key] copy];
        [self.accountRefreshes removeObjectForKey:key];
    }
    if (error.code == NCLRAuthSessionErrorAuthorizationRequired) {
        NCLRWriteAccountSecret(NCLRAuthRefreshKey(key), nil);
        NCLRWriteAccountSecret(NCLRAuthCachedMicrosoftKey(key), nil);
    }
    for (void (^waiter)(NSDictionary *, NSError *) in waiters) {
        dispatch_async(dispatch_get_main_queue(), ^{
            waiter(nil, [self isAccountRefreshCurrent:key generation:generation] ? error : [self accountChangedError]);
        });
    }
}

- (void)refreshAccount:(NSDictionary *)account
            completion:(void (^)(NSDictionary *, NSError *))completion {
    NSUInteger generation = 0;
    NSString *key = account[@"key"];
    if (![account[@"type"] isEqual:@"msa"] || key.length == 0) {
        completion(nil, [self renewalErrorWithCode:NCLRAuthSessionErrorAuthorizationRequired
            message:@"当前账号没有可续期的 Microsoft 登录凭据。"]);
        return;
    }
    @synchronized (self.accountRefreshes) {
        if (!NCLRSavedOnlineAccounts()[key]) {
            completion(nil, [self accountChangedError]);
            return;
        }
        NSArray *waiters = self.accountRefreshes[key];
        if (waiters.count) {
            self.accountRefreshes[key] = [waiters arrayByAddingObject:[completion copy]];
            return;
        }
        self.accountRefreshes[key] = @[[completion copy]];
        [self beginAccountRefresh:key];
        generation = self.accountGenerations[key].unsignedIntegerValue;
    }
    NSString *refreshToken = NCLRAuthRefreshToken(key);
    if (refreshToken.length == 0) {
        NSString *microsoftToken = NCLRAuthCachedMicrosoftToken(key);
        if (microsoftToken.length == 0 || NCLRTokenExpired(microsoftToken)) {
            [self completeRenewalFailure:key generation:generation error:[self renewalErrorWithCode:
                NCLRAuthSessionErrorAuthorizationRequired
                message:@"保存的 Microsoft 续期凭据不完整，请重新登录。"]];
            return;
        }
        [self exchangeCachedMicrosoftToken:microsoftToken account:account generation:generation];
        return;
    }
    NSString *clientId = NCLRStore.shared.clientId;
    if (clientId.length == 0) clientId = kNCLRDefaultClientID;
    NCLRAuthSession *session = [[NCLRAuthSession alloc] initWithURLSession:self.authSession];
    [session renewWithRefreshToken:refreshToken clientId:clientId preserveTokens:YES
        completion:^(NCLRAuthSessionResult *result, NSError *error) {
        if (error) { [self completeRenewalFailure:key generation:generation error:error]; return; }
        if (result.microsoftAccessToken.length == 0) {
            [self completeRenewalFailure:key generation:generation error:[self renewalErrorWithCode:
                NCLRAuthSessionErrorInvalidResponse message:@"Microsoft 续期响应不完整，请稍后重试。"]];
            return;
        }
        if (![self persistRenewalTokens:result account:account generation:generation]) {
            [self completeRenewalFailure:key generation:generation error:[self isAccountRefreshCurrent:key generation:generation]
                ? [self renewalErrorWithCode:NCLRAuthSessionErrorServerOrNetwork
                    message:@"无法保存续期凭据，请稍后重试。"] : [self accountChangedError]];
            return;
        }
        [self exchangeCachedMicrosoftToken:result.microsoftAccessToken account:account generation:generation];
    }];
}

- (void)exchangeCachedMicrosoftToken:(NSString *)microsoftToken account:(NSDictionary *)account
                          generation:(NSUInteger)generation {
    NCLRAuthSession *session = [[NCLRAuthSession alloc] initWithURLSession:self.authSession];
    [session exchangeMicrosoftAccessToken:microsoftToken
        completion:^(NCLRAuthSessionResult *result, NSError *error) {
        NSString *key = account[@"key"];
        NSArray *waiters;
        @synchronized (self.accountRefreshes) {
            if (![self isAccountRefreshCurrent:key generation:generation]) return;
            waiters = [self.accountRefreshes[key] copy];
            [self.accountRefreshes removeObjectForKey:key];
        }
        if (!error && ![self isAccountRefreshCurrent:key generation:generation]) {
            error = [self accountChangedError];
        }
        if (!error) result.refreshToken = NCLRAuthRefreshToken(key);
        [self finishAccountRefresh:account key:key generation:generation result:result error:error waiters:waiters];
    }];
}

- (void)finishAccountRefresh:(NSDictionary *)account key:(NSString *)key generation:(NSUInteger)generation
                     result:(NCLRAuthSessionResult *)result error:(NSError *)error waiters:(NSArray *)waiters {
    NSDictionary *renewed = nil;
    if (!error) {
        @synchronized (self.accountGenerations) {
            if (![self isAccountRefreshCurrent:key generation:generation]) {
                error = [self accountChangedError];
            } else if (![result.uuid.lowercaseString isEqual:account[@"uuid"]]) {
                error = [self renewalErrorWithCode:NCLRAuthSessionErrorAuthorizationRequired
                    message:@"续期后返回了另一个 Minecraft 账号，请重新登录。"];
            } else if ([self storeSession:result refreshToken:result.refreshToken]) {
                renewed = NCLRSavedOnlineAccounts()[key];
            } else {
                error = [self renewalErrorWithCode:NCLRAuthSessionErrorServerOrNetwork
                    message:@"无法保存续期后的登录凭据，请稍后重试。"];
            }
        }
        if (!error) {
            [[NSNotificationCenter defaultCenter] postNotificationName:NCLRAuthSessionChangedNotification
                object:self userInfo:@{@"key": key}];
        }
    }
    for (void (^waiter)(NSDictionary *, NSError *) in waiters) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (![self isAccountRefreshCurrent:key generation:generation]) {
                waiter(nil, [self accountChangedError]);
            } else {
                waiter(renewed, error);
            }
        });
    }
    @synchronized (self.accountRefreshes) {
        [self.accountRefreshes removeObjectForKey:key];
    }
}

- (void)refreshSelectedAccount:(void (^)(NSError *))completion {
    NSDictionary *account = self.selectedAccount;
    if (!account || ![account[@"type"] isEqual:@"msa"]) { completion(nil); return; }
    NSString *token = NCLRReadAccountSecret(account[@"key"]);
    if (token.length && !NCLRTokenExpired(token)) { completion(nil); return; }
    [self refreshAccount:account completion:^(NSDictionary *renewed, NSError *error) {
        if (error) {
            completion(error);
            return;
        }
        if ([self.selectedAccount[@"key"] isEqual:account[@"key"]]) [self loadMicrosoftAccount:renewed];
        completion(nil);
    }];
}

- (void)selectAccount:(NSDictionary *)account {
    if ([account[@"type"] isEqual:@"msa"]) [self loadMicrosoftAccount:account];
    [NSUserDefaults.standardUserDefaults setObject:account[@"key"] forKey:NCLRSelectedAccountKey];
    [[NSNotificationCenter defaultCenter] postNotificationName:NCLRAvatarUpdatedNotification object:self];
}

- (BOOL)removeAccount:(NSDictionary *)account {
    NSString *key = account[@"key"];
    if ([account[@"type"] isEqual:@"offline"]) {
        NSString *path = [NCLROfflineDirectory() stringByAppendingPathComponent:account[@"file"]];
        NSError *error = nil;
        if (![NSFileManager.defaultManager removeItemAtPath:path error:&error] &&
            !([error.domain isEqual:NSCocoaErrorDomain] && error.code == NSFileNoSuchFileError)) return NO;
    } else {
        NSUInteger previousGeneration = self.accountGenerations[key].unsignedIntegerValue;
        [self beginAccountRefresh:key];
        NSArray *secretKeys = @[key, NCLRAuthRefreshKey(key), NCLRAuthCachedMicrosoftKey(key)];
        NSMutableDictionary<NSString *, NSString *> *savedSecrets = [NSMutableDictionary dictionary];
        for (NSString *secretKey in secretKeys) {
            NSString *value = NCLRReadAccountSecret(secretKey);
            if (value.length) savedSecrets[secretKey] = value;
            if (!NCLRWriteAccountSecret(secretKey, nil)) {
                self.accountGenerations[key] = @(previousGeneration);
                for (NSString *restoreKey in savedSecrets) {
                    NCLRWriteAccountSecret(restoreKey, savedSecrets[restoreKey]);
                }
                return NO;
            }
        }
        NCLRSetOnlineAccount(key, nil);
        if ([account[@"type"] isEqual:@"msa"] && [self.uuid isEqual:account[@"uuid"]]) {
            [self loadMicrosoftAccount:nil];
        }
    }
    NSArray *waiters;
    @synchronized (self.accountRefreshes) {
        waiters = [self.accountRefreshes[key] copy];
        [self.accountRefreshes removeObjectForKey:key];
    }
    for (void (^waiter)(NSDictionary *, NSError *) in waiters) {
        dispatch_async(dispatch_get_main_queue(), ^{ waiter(nil, [self accountChangedError]); });
    }
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    if ([[defaults stringForKey:NCLRSelectedAccountKey] isEqual:key]) {
        [defaults removeObjectForKey:NCLRSelectedAccountKey];
    }
    [[NSNotificationCenter defaultCenter] postNotificationName:NCLRAvatarUpdatedNotification object:self];
    return YES;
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
            dispatch_async(dispatch_get_main_queue(), ^{ weakSelf.session = nil; });
            if (error != nil || callbackURL == nil) {
                BOOL cancelled = callbackURL == nil && (!error ||
                    ([error.domain isEqual:ASWebAuthenticationSessionErrorDomain] &&
                     error.code == ASWebAuthenticationSessionErrorCodeCanceledLogin));
                dispatch_async(dispatch_get_main_queue(), ^{
                    completion(nil, nil, cancelled ? nil : error.localizedDescription);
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
                NSString *refreshToken = NCLRString(json[@"refresh_token"]);
                if (refreshToken.length == 0) {
                    dispatch_async(dispatch_get_main_queue(), ^{
                        completion(nil, nil, @"Microsoft 未返回续期凭据，请重新登录。");
                    });
                    return;
                }
                NCLRAuthSession *session = [[NCLRAuthSession alloc] initWithURLSession:weakSelf.authSession];
                [session exchangeMicrosoftAccessToken:access completion:^(NCLRAuthSessionResult *result, NSError *error) {
                    [weakSelf completeMicrosoftSession:result refreshToken:refreshToken completion:completion];
                }];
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
            NSString *refreshToken = NCLRString(json[@"refresh_token"]);
            if (refreshToken.length == 0) {
                dispatch_async(dispatch_get_main_queue(), ^{
                    completion(nil, nil, @"Microsoft 未返回续期凭据，请重新登录。");
                });
                return;
            }
            NCLRAuthSession *session = [[NCLRAuthSession alloc] initWithURLSession:weakSelf.authSession];
            [session exchangeMicrosoftAccessToken:accessToken completion:^(NCLRAuthSessionResult *result, NSError *error) {
                [weakSelf completeMicrosoftSession:result refreshToken:refreshToken completion:completion];
            }];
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

- (void)refreshAppearance:(void (^)(NSDictionary *))completion {
    NSString *uuid = self.uuid;
    NSString *token = self.token;
    if (!uuid.length || !token.length) return;
    if (NCLRTokenExpired(token)) {
        [self refreshSelectedAccount:^(NSError *error) {
            if (!error) [self refreshAppearance:completion];
        }];
        return;
    }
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
                 token:(NSString *)token
            completion:(void (^)(NSString *))completion {
    if (png.length == 0) {
        completion(@"皮肤文件为空");
        return;
    }
    if (token.length == 0 || NCLRTokenExpired(token)) {
        completion(@"请先登录 Microsoft 正版账号");
        return;
    }
    NSString *boundary = [NSString stringWithFormat:@"NCLR-%@", NSUUID.UUID.UUIDString];
    NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:
        [NSURL URLWithString:@"https://api.minecraftservices.com/minecraft/profile/skins"]];
    request.HTTPMethod = @"POST";
    request.timeoutInterval = 25.0;
    [request setValue:[@"Bearer " stringByAppendingString:token] forHTTPHeaderField:@"Authorization"];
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

- (void)completeMicrosoftSession:(NCLRAuthSessionResult *)result refreshToken:(NSString *)refreshToken
                     completion:(NCLRAuthCompletion)completion {
    if (!result) {
        completion(nil, nil, @"无法完成 Microsoft 登录，请重试。");
        return;
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        if (![self storeSession:result refreshToken:refreshToken]) {
            completion(nil, nil, @"无法保存 Microsoft 登录凭据。");
            return;
        }
        NSDictionary *account = NCLRSavedOnlineAccounts()[NCLRAccountID(@"msa", result.uuid.lowercaseString)];
        [self loadMicrosoftAccount:account];
        [self.authSafari dismissViewControllerAnimated:YES completion:nil];
        self.authSafari = nil;
        [self reportProgress:1.0 status:@"登录完成"];
        completion(result.accessToken, result.playerName, nil);
    });
}
@end

BOOL NCLRRoomCanRequireMicrosoft(void) {
    return [NCLRAuth.shared.selectedAccount[@"type"] isEqual:@"msa"];
}

#pragma mark - UI helpers

static NSDictionary<NSString *, UIColor *> *NCLRLauncherPageColors(void) {
    return @{
        @"canvas": NCLRCanvas(), @"surface": NCLRSurface(), @"sunken": NCLRSunkenSurface(),
        @"raised": NCLRRaisedSurface(), @"accent": NCLRAccent(),
        @"primaryInk": NCLRDarkMode ? UIColor.blackColor : UIColor.whiteColor,
        @"title": NCLRColor(1, 1, 1, 1), @"ink": NCLRColor(.94, .94, .94, 1),
        @"toolbarForeground": NCLRSidebarSelectedForeground(),
        @"detail": NCLRColor(.62, .62, .62, 1), @"heroDetail": NCLRColor(.64, .64, .64, 1),
        @"status": NCLRColor(.65, .65, .65, 1), @"note": NCLRColor(.50, .50, .50, 1),
        @"rowTitle": NCLRColor(.96, .96, .96, 1), @"current": NCLRColor(.95, .95, .95, 1),
        @"subdued": NCLRColor(.58, .58, .58, 1), @"progressLabel": NCLRColor(.92, .92, .92, 1),
        @"versionTrack": NCLRColor(.95, .95, .95, .17), @"versionProgress": NCLRColor(.25, .75, .48, 1),
        @"warningTitle": NCLRColor(.95, .42, .42, 1), @"warningBody": NCLRColor(.78, .62, .62, 1),
        @"orange": UIColor.systemOrangeColor, @"body": NCLRColor(.70, .70, .70, 1),
        @"caption": NCLRColor(.76, .76, .76, 1), @"diagnostics": NCLRColor(.85, .85, .85, 1),
        @"mouseHint": NCLRColor(.66, .66, .66, 1), @"sceneCaption": NCLRColor(.78, .78, .78, 1),
        @"clearFill": [UIColor colorWithRed:.75 green:.12 blue:.12 alpha:.10],
        @"clearInk": [UIColor colorWithRed:.75 green:.12 blue:.12 alpha:1],
    };
}

static NSArray<NSDictionary *> *NCLRLauncherVersionRows(BOOL home) {
    NCLRStore *store = NCLRStore.shared;
    NSMutableArray *rows = [NSMutableArray arrayWithCapacity:store.versions.count];
    [store.versions enumerateObjectsUsingBlock:^(NCLRVersion *version, NSUInteger index, BOOL *stop) {
        BOOL current = [version.identifier isEqualToString:store.selectedVersion];
        NSString *detail = version.javaProfile
            ? [NSString stringWithFormat:@"Fabric%@ · 单人及多人游戏", version.gameVersion] : @"Native26.3";
        if (!home) detail = [detail stringByAppendingFormat:@"\n%@ · %@ · %@",
            version.useSharedResources ? @"共享资源" : @"独立资源",
            version.useSharedKeymap ? @"共享按键" : @"独立按键",
            version.useSharedGameSettings ? @"共享游戏设置" : @"独立游戏设置"];
        NSString *badge = current ? @"当前" : version.installed ? @"已创建" : @"配置";
        NSString *iconPath = [[NCLRStore.shared.versionsDirectory stringByAppendingPathComponent:version.identifier]
            stringByAppendingPathComponent:@"icon.png"];
        UIImage *icon = [UIImage imageWithContentsOfFile:iconPath];
        [rows addObject:@{@"id": version.identifier, @"title": version.name, @"detail": detail,
                          @"index": @(index), @"current": @(current), @"badge": badge,
                          @"icon": icon ?: [NSNull null], @"canEdit": @YES,
                          @"canDelete": @(store.versions.count > 1)}];
    }];
    return rows;
}

@interface NCLRPageController : UIViewController
@property (nonatomic, strong) UIScrollView *scroll;
@property (nonatomic, strong) NCLRLauncherPageContent *pageContent;
@property (nonatomic, strong) UIStackView *stack;
@property (nonatomic, strong) NSLayoutConstraint *stackLeading;
@property (nonatomic, strong) NSLayoutConstraint *stackTrailing;
@property (nonatomic, copy) void (^onDataChanged)(void);
@property (nonatomic, copy) void (^onOpenAccount)(void);
@property (nonatomic, copy) void (^onOpenDownload)(NSInteger category);
- (void)setupPage;
- (void)hostPage:(NSString *)page values:(NSDictionary *)values
          action:(void (^)(NSString *name, NSDictionary *values))action;
- (UILabel *)label:(NSString *)text size:(CGFloat)size weight:(UIFontWeight)weight color:(UIColor *)color;
- (UIView *)card;
- (UIButton *)button:(NSString *)title action:(SEL)action primary:(BOOL)primary;
- (UILabel *)eyebrow:(NSString *)text;
- (UIView *)rowWithTitle:(NSString *)title detail:(NSString *)detail;
@end

@implementation NCLRPageController
- (BOOL)prefersHomeIndicatorAutoHidden {
    return YES;
}
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures {
    return UIRectEdgeBottom;
}

- (void)hostPage:(NSString *)page values:(NSDictionary *)values
          action:(void (^)(NSString *, NSDictionary *))action {
    self.pageContent = [[NCLRLauncherPageContent alloc] initWithPage:page values:values
                                                             colors:NCLRLauncherPageColors() action:action];
    UIViewController *child = self.pageContent.controller;
    [self addChildViewController:child];
    UIView *content = child.view;
    content.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:content];
    [NSLayoutConstraint activateConstraints:@[
        [content.leadingAnchor constraintEqualToAnchor:self.view.leadingAnchor],
        [content.trailingAnchor constraintEqualToAnchor:self.view.trailingAnchor],
        [content.topAnchor constraintEqualToAnchor:self.view.topAnchor],
        [content.bottomAnchor constraintEqualToAnchor:self.view.bottomAnchor],
    ]];
    [child didMoveToParentViewController:self];
}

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

// The wardrobe uses neutral lighting. Home uses a warm key and cooler sky fill.
@interface NCLRPlayerSkin : NSObject
+ (void)addTo:(SCNNode *)rig skin:(UIImage *)skin slim:(BOOL)slim spreadArms:(BOOL)spread;
@end

@interface NCLRPlayerStage : SCNView
@property (nonatomic, readonly) BOOL skyIsland;
- (void)setPlayerYaw:(CGFloat)radians;
- (instancetype)initWithFrame:(CGRect)frame skyIsland:(BOOL)skyIsland;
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
        material.diffuse.mipFilter = SCNFilterModeNone;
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
    return [self initWithFrame:frame skyIsland:NO];
}

- (instancetype)initWithFrame:(CGRect)frame skyIsland:(BOOL)skyIsland {
    self = [super initWithFrame:frame options:nil];
    if (!self) return nil;
    _skyIsland = skyIsland;
    self.scene = [SCNScene scene];
    self.backgroundColor = UIColor.clearColor;
    self.opaque = NO;
    self.antialiasingMode = SCNAntialiasingModeNone;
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
    _yaw = skyIsland ? M_PI_4 : -0.55;
    [self addGestureRecognizer:[[UIPanGestureRecognizer alloc] initWithTarget:self action:@selector(rotatePlayer:)]];
    [self showSkin:nil cape:nil slim:NO];
    return self;
}

- (void)didMoveToWindow {
    [super didMoveToWindow];
    self.playing = !self.skyIsland && self.window != nil && !UIAccessibilityIsReduceMotionEnabled();
}

- (void)updateSunlight {
    if (!self.skyIsland) return;
    // Project the sun to the right onto the skin as the player turns.
    CGFloat front = sin(_yaw) * 0.94 - cos(_yaw) * 0.34;
    CGFloat right = cos(_yaw) * 0.94 + sin(_yaw) * 0.34;
    CGFloat irradiance[] = {front, right, -front, -right, 0.72, 0};
    for (NSUInteger face = 0; face < 6; face++) {
        CGFloat key = MAX(0, irradiance[face]);
        UIColor *tint = [UIColor colorWithRed:0.82 + 0.18 * key green:0.86 + 0.07 * key
                                         blue:0.99 - 0.21 * key alpha:1];
        [_model enumerateChildNodesUsingBlock:^(SCNNode *part, BOOL *stop) {
            if (face < part.geometry.materials.count) part.geometry.materials[face].multiply.contents = tint;
        }];
    }
}

- (void)rotatePlayer:(UIPanGestureRecognizer *)gesture {
    [self setPlayerYaw:_yaw + [gesture translationInView:self].x * 0.018];
    [gesture setTranslation:CGPointZero inView:self];
}

- (void)setPlayerYaw:(CGFloat)radians {
    _yaw = radians;
    _model.eulerAngles = SCNVector3Make(0, _yaw, 0);
    [self updateSunlight];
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
    if (self.skyIsland && !skin) skin = [UIImage imageNamed:@"NCLRDefaultSteve"];
    [_model removeFromParentNode];
    _model = [SCNNode node];
    [self.scene.rootNode addChildNode:_model];
    _model.eulerAngles = SCNVector3Make(0, _yaw, 0);
    if (skin.CGImage) {
        [NCLRPlayerSkin addTo:_model skin:skin slim:slim spreadArms:NO];
    } else {
        CGFloat arm = slim ? 3 : 4;
        UIColor *face = [UIColor colorWithRed:0.80 green:0.58 blue:0.44 alpha:1];
        UIColor *shirt = NCLRAccent();
        UIColor *trousers = [UIColor colorWithRed:0.19 green:0.28 blue:0.40 alpha:1];
        [self boxWithAtlas:nil uv:CGPointZero size:SCNVector3Make(8,8,8)
                  position:SCNVector3Make(0,12,0) atlasHeight:64 color:face];
        [self boxWithAtlas:nil uv:CGPointZero size:SCNVector3Make(8,12,4)
                  position:SCNVector3Make(0,2,0) atlasHeight:64 color:shirt];
        for (NSInteger sign = -1; sign <= 1; sign += 2) {
            [self boxWithAtlas:nil uv:CGPointZero size:SCNVector3Make(arm,12,4)
                      position:SCNVector3Make(sign*(4+arm/2),2,0) atlasHeight:64 color:shirt];
            [self boxWithAtlas:nil uv:CGPointZero size:SCNVector3Make(4,12,4)
                      position:SCNVector3Make(sign*2,-10,0) atlasHeight:64 color:trousers];
        }
    }
    if (cape) {
        SCNNode *cloth = [self boxWithAtlas:cape uv:CGPointZero size:SCNVector3Make(10,16,1)
              position:SCNVector3Make(0,-0.4,-3.0) atlasHeight:32 color:NCLRAccent()];
        // The cape artwork faces away from the player (-Z), opposite the skin front.
        NSMutableArray<SCNMaterial *> *faces = [cloth.geometry.materials mutableCopy];
        [faces exchangeObjectAtIndex:0 withObjectAtIndex:2];
        cloth.geometry.materials = faces;
        cloth.eulerAngles = SCNVector3Make(0.14,0,0);
    }
    [self updateSunlight];
    if (!self.skyIsland && !UIAccessibilityIsReduceMotionEnabled()) {
        SCNAction *up = [SCNAction moveByX:0 y:0.45 z:0 duration:1.6];
        up.timingMode = SCNActionTimingModeEaseInEaseOut;
        [_model runAction:[SCNAction repeatActionForever:[SCNAction sequence:@[up, up.reversedAction]]]];
    }
}
@end

static NSString *NCLRRunningInstanceID;

// The game builds the HUD on UIKit's main thread. Install the custom view
// before this frame can enter the Metal submit queue, including during boot
// (the loading window above the menu still owns the transition).
static bool NCLRPrepareMenuSurface(uint64_t surface) {
    if (!NSThread.isMainThread) return false;
    NCLRDisplayCadence *cadence = NCLRActiveGame;
    if (!cadence.display || cadence.display.paused) return false;
    return [NCLRMenuRuntime prepareSurface:surface inScene:cadence.launcher.windowScene];
}

// Only the event loop and window survive a return to the launcher. Drop both
// the UIKit overlay and Rust's active document, including any pending press.
static void NCLRStopGameMenu(void) {
    [NCLRMenuRuntime stop];
    horizon_ios_free_string(horizon_ios_game_menu("activate", "", ""));
}

static void NCLRStartGameGyro(UIWindowScene *scene) {
    NCLRInputPreferences *input = NCLRInputPreferences.shared;
    if (input.gyroEnabled) {
        [NCLRGyro.shared startWithScene:scene sensitivity:input.gyroSensitivity
                                invertX:input.gyroInvertX invertY:input.gyroInvertY];
    }
}

static void NCLRPauseGameServices(void) {
    NCLRSetPressureForeground(false);
    atomic_store(&NCLRGameRunning, false);
    NCLRFinishGameBackground(NO);
    NCLRHardwareGameActive = NO;
    [[NCLRKeyMouseSynthHost shared] stop];
    [NCLRLauncherPageContent setHomeRefreshPaused:NO];
    [NCLRHardwareInput.shared refreshPointerLock];
    [NCLRHardwareInput.shared stop];
    [NCLRGyro.shared stop];
    NCLRGameAudioActive = NO;
    [[AVAudioSession sharedInstance] setActive:NO
                                   withOptions:AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation
                                         error:nil];
}

static void NCLRShowLauncher(NCLRDisplayCadence *cadence, CADisplayLink *link) {
    UIWindow *launcher = cadence.launcher;
    UIWindowScene *scene = launcher.windowScene;
    if (scene && scene.activationState != UISceneActivationStateForegroundActive) return;
    UIWindow *game = nil;
    for (UIWindow *window in scene.windows) {
        if (!window.hidden && [NSStringFromClass(window.class) isEqualToString:@"WinitUIWindow"]) {
            game = window;
            if (window.isKeyWindow) break;
        }
    }
    // The session has been torn down. Never wake it without a new login.
    if (!game) game = cadence.game;
    NCLRStopGameMenu();
    cadence.game = game;
    link.paused = YES;
    [cadence.loading dismissLoading];
    cadence.loading = nil;
    NCLRPauseGameServices();
    if (NCLRLaunchProbeTimer) NCLRLaunchProbeStop();
    launcher.userInteractionEnabled = YES;
    [launcher makeKeyAndVisible];
    game.hidden = YES;
    [NCLRStore.shared captureSharedSettings];
    NCLRRunningInstanceID = nil;
    [NCLRMultiplayerRoomsController finishRoom];
    unsetenv("HORIZON_SESSION_FILE");
    unsetenv("HORIZON_PLAYER_NAME");
    unsetenv("HORIZON_OFFLINE_SKIN");
    unsetenv("HORIZON_OFFLINE_CAPE");
    unsetenv("HORIZON_OFFLINE_SKIN_MODEL");
    [NSFileManager.defaultManager removeItemAtPath:[NSTemporaryDirectory()
        stringByAppendingPathComponent:@"nclr-session.json"] error:nil];
    NCLRResumeWasmQueue();
    if (cadence.didReturn) cadence.didReturn();
    NCLRLog(@"game session dropped: footprint=%.1fMB", NCLRLaunchMemoryNow().footprint_mb);
}

static BOOL NCLRResumeTitle(UIWindow *launcher, NCLRGameLoading *loading) {
    NCLRDisplayCadence *cadence = NCLRActiveGame;
    UIWindow *game = cadence.game;
    if (!game || cadence.launcher != launcher || !cadence.display.paused ||
        game.windowScene != launcher.windowScene ||
        launcher.windowScene.activationState != UISceneActivationStateForegroundActive ||
        !horizon_ios_resume_title()) return NO;
    cadence.loading = loading;
    cadence.didReturn = loading.didReturn;
    [cadence refreshDisplay:nil];
    NCLRRunningInstanceID = NCLRStore.shared.selected.storageID;
    NCLRHardwareGameActive = YES;
    NCLRGameAudioActive = YES;
    NCLRConfigureAudioSessionForMixing();
    horizon_ios_audio_output_changed();
    atomic_store(&NCLRGameRunning, true);
    NCLRSetPressureForeground(true);
    [NCLRLauncherPageContent setHomeRefreshPaused:YES];
    launcher.userInteractionEnabled = NO;
    [game makeKeyAndVisible];
    launcher.hidden = YES;
    horizon_ios_set_mouse_look_sensitivity(NCLRInputPreferences.shared.mouseLookSensitivity);
    [NCLRHardwareInput.shared start];
    if (NCLRKeyMouseSynthEnabled() && NCLRSynthRelayActive()) {
        [[NCLRKeyMouseSynthHost shared] start];
    }
    [NCLRHardwareInput.shared startTouchHaptics];
    NCLRStartGameGyro(game.windowScene);
    NCLRLaunchProbeStart();
    cadence.display.paused = NO;
    CFRunLoopWakeUp(CFRunLoopGetMain());
    NCLRLog(@"game restart requested: footprint=%.1fMB", NCLRLaunchMemoryNow().footprint_mb);
    return YES;
}

@interface NCLRGameLaunchCoordinator : NSObject
+ (int)runFromWindow:(UIWindow *)launcherWindow resources:(NSString *)resources
            gameHome:(NSString *)game sessionPath:(NSString *)sessionPath loading:(NCLRGameLoading *)loading;
@end

// Consume one-shot requests before any engine workers access these files.
static void NCLRPrepareShaderCaches(void) {
    NSUserDefaults *prefs = NSUserDefaults.standardUserDefaults;
    [prefs registerDefaults:@{@"nclr.shader.metal": @YES, @"nclr.shader.volume": @YES, @"nclr.shader.ir": @YES}];
    NSFileManager *fm = NSFileManager.defaultManager;
    NSString *base = [NSHomeDirectory() stringByAppendingPathComponent:@"Library/Caches"];
    NSString *marker = [base stringByAppendingPathComponent:@"nclr-pack-loading-v1"];
    BOOL interrupted = [fm fileExistsAtPath:marker];
    if (interrupted) {
        [fm removeItemAtPath:marker error:nil];
        NSLog(@"NCLR: previous shader load interrupted; bypassing archives for this run");
    }
    if ([prefs boolForKey:@"nclr.shader.clearNextLaunch"]) {
        BOOL ok = YES;
        for (NSString *name in @[@"NCLR-Metal-v1", @"nclr-ir-2da1c007-naga30-v1", @"nclr-ir-2da1c007-naga30-v2"]) {
            NSString *path = [base stringByAppendingPathComponent:name];
            NSError *error = nil;
            if ([fm fileExistsAtPath:path] && ![fm removeItemAtPath:path error:&error]) {
                NSLog(@"NCLR: shader cache cleanup failed for %@ (%@)", name, error);
                ok = NO;
            }
        }
        if (ok) [prefs setBool:NO forKey:@"nclr.shader.clearNextLaunch"];
    }
    if (interrupted) setenv("NCLR_RECOVER_SHADERS", "1", 1);
    if (interrupted || ![prefs boolForKey:@"nclr.shader.metal"]) setenv("NCLR_DISABLE_METAL_ARCHIVE", "1", 1);
    if (![prefs boolForKey:@"nclr.shader.ir"]) setenv("NCLR_SHADER_CACHE", "", 1);
    if (![prefs boolForKey:@"nclr.shader.volume"]) setenv("NCLR_DISABLE_VOLUME_OPT", "1", 1);
}

@implementation NCLRGameLaunchCoordinator
+ (int)runFromWindow:(UIWindow *)launcherWindow resources:(NSString *)resources
            gameHome:(NSString *)game sessionPath:(NSString *)sessionPath loading:(NCLRGameLoading *)loading {
    NSFileManager *files = NSFileManager.defaultManager;
    NSInteger screenLimit = launcherWindow.screen.maximumFramesPerSecond;
    NSInteger displayHz = NCLRDisplayHz(launcherWindow.screen);
    NCLRPrepareShaderCaches();
    setenv("HORIZON_IOS_FPS", [NSString stringWithFormat:@"%ld", (long)displayHz].UTF8String, 1);
    [NCLRStore.shared syncJavaNativeProfile];
    setenv("HORIZON_OLDER_SERVERS", NCLRMoreServerVersionsEnabled() ? "1" : "0", 1);
    unsetenv("HORIZON_NO_AUDIO");
    setenv("HORIZON_NO_DISCORD", "1", 1);
    NCLRInputPreferences *input = NCLRInputPreferences.shared;
    unsetenv("NCLR_SHOW_TOUCH_CURSOR");
    unsetenv("NCLR_SHARED_CUSTOM_CURSOR");
    unsetenv("NCLR_VIRTUAL_CURSOR_PNG");
    unsetenv("NCLR_VIRTUAL_CURSOR_POINTS");
    unsetenv("NCLR_MENU_CURSOR_PNG");
    unsetenv("NCLR_MENU_CURSOR_SIZE_POINTS");
    // The engine can switch back to a hardware pointer while a game is running.
    BOOL directCursor = !input.virtualMouse && input.showTouchCursor;
    if (directCursor) setenv("NCLR_SHOW_TOUCH_CURSOR", "1", 1);
    // Prepare custom artwork before atlas creation, even for mice connected later.
    NSURL *virtualCursor = [NCLRLauncherPageContent customVirtualCursorURL];
    if (virtualCursor) {
        setenv("NCLR_SHARED_CUSTOM_CURSOR", "1", 1);
    } else if (input.virtualMouse || directCursor) {
        virtualCursor = [NCLRLauncherPageContent builtinVirtualCursorURL];
    }
    if (virtualCursor) {
        setenv("NCLR_VIRTUAL_CURSOR_PNG", virtualCursor.fileSystemRepresentation, 1);
        NSString *points = @([NCLRLauncherPageContent virtualCursorPoints]).stringValue;
        setenv("NCLR_VIRTUAL_CURSOR_POINTS", points.UTF8String, 1);
    }
    BOOL padCursor = NCLRCurrentInputRoute() == NCLRInputRoutePad;
    if (padCursor) {
        // iPad draws the packaged menu pointer image at 22 points.
        setenv("NCLR_MENU_CURSOR_SIZE_POINTS", "22", 1);
    }
    if (input.mouseCursorStyle != NCLRMouseCursorSystem || padCursor) {
        NSURL *custom = NCLRCustomMouseCursorURL();
        BOOL ownImage = input.mouseCursorStyle == NCLRMouseCursorCustom && NCLRReadMouseCursorPNG(custom);
        NSURL *bundled = [NSBundle.mainBundle URLForResource:@"NCLRMenuCursor" withExtension:@"png"];
        if (!ownImage && NCLRCursorImageIsDot(bundled)) {
            // The package still carries the old dot (or no cursor at all): draw
            // the Windows arrow instead, so the pointer is a pointer.
            bundled = NCLRArrowCursorURL();
        }
        NSURL *cursor = ownImage ? custom : bundled;
        if (cursor) {
            setenv("NCLR_MENU_CURSOR_PNG", cursor.fileSystemRepresentation, 1);
            if (!ownImage && UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPhone) {
                // 9 points reads as a pointer and stays out of the way.
                setenv("NCLR_MENU_CURSOR_SIZE_POINTS", "9", 1);
            }
        }
    }
    // The engine picks HDR10 whenever the surface's colorspaces list it, and an
    // SDR panel can still list it; on those screens the HDR10 frame presented
    // black. "off" matches no HDR output name, so the renderer stays SDR.
    BOOL displayHDR = NCLRDisplayOffersHDR();
    if (displayHDR) {
        unsetenv("HORIZON_HDR_OUTPUT");
    } else {
        setenv("HORIZON_HDR_OUTPUT", "off", 1);
    }
    NCLRLaunchMemory terrainMemory = NCLRLaunchMemoryNow();
    double terrainLimit = terrainMemory.available_mb > 0.0
        ? terrainMemory.footprint_mb + terrainMemory.available_mb : 0.0;
    char physicalMiB[32], limitMiB[32];
    snprintf(physicalMiB, sizeof physicalMiB, "%.0f",
             (double)NSProcessInfo.processInfo.physicalMemory / (1024.0 * 1024.0));
    snprintf(limitMiB, sizeof limitMiB, "%.0f", terrainLimit);
    setenv("NCLR_PHYSICAL_MIB", physicalMiB, 1);
    setenv("NCLR_LIMIT_MIB", limitMiB, 1);
    // Both paths have prepared the selected instance, account and controller.
    // Reuse only the event loop and its window. Never start winit twice.
    if (NCLRActiveGame) {
        if (NCLRResumeTitle(launcherWindow, loading)) return 0;
        NCLRStopGameMenu();
        [loading dismissLoading];
        [NCLRStore.shared captureSharedSettings];
        unsetenv("HORIZON_SESSION_FILE");
        [files removeItemAtPath:sessionPath error:nil];
        NCLRRoomLaunchCleanup();
        return 6;
    }
    NCLRGameAudioActive = YES;
    NCLRConfigureAudioSessionForMixing();
    // This call starts winit only now. The patched winit attaches to the
    // already-running UIApplication and drives its loop without a second
    // UIApplicationMain.
    NCLRDisplayCadence *cadence = [NCLRDisplayCadence new];
    cadence.loading = loading;
    cadence.launcher = launcherWindow;
    cadence.didReturn = loading.didReturn;
    // Hiding a retained UIWindow does not end the app's foreground session.
    [NCLRLauncherPageContent setHomeRefreshPaused:YES];
    launcherWindow.userInteractionEnabled = NO;
    [launcherWindow resignKeyWindow];
    launcherWindow.hidden = YES;
    CADisplayLink *display = [CADisplayLink displayLinkWithTarget:cadence selector:@selector(displayTick:)];
    cadence.display = display;
    [cadence refreshDisplay:nil];
    for (NSNotificationName name in @[NSProcessInfoPowerStateDidChangeNotification,
                                      NSProcessInfoThermalStateDidChangeNotification,
                                      UIScreenModeDidChangeNotification,
                                      UIApplicationDidBecomeActiveNotification]) {
        [NSNotificationCenter.defaultCenter addObserver:cadence selector:@selector(refreshDisplay:)
                                                  name:name object:nil];
    }
    [display addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
    NCLRActiveGame = cadence;
    NCLRRunningInstanceID = NCLRStore.shared.selected.storageID;
    horizon_ios_set_menu_presenter(NCLRPrepareMenuSurface);
    horizon_ios_attach_launcher();
    NCLRStartGameGyro(launcherWindow.windowScene);
    // The engine reports load failures on stderr; on a phone that goes to the
    // system log, which the person cannot read. Keep a copy beside the game
    // files so a failing world can be diagnosed from the device.
    NSString *engineLog = [NCLRDocuments() stringByAppendingPathComponent:@"engine.log"];
    NSString *previousLog = [engineLog stringByAppendingString:@".previous"];
    fflush(stdout);
    fflush(stderr);
    if (rename(engineLog.fileSystemRepresentation, previousLog.fileSystemRepresentation) != 0 &&
        errno != ENOENT) {
        NCLRLog(@"engine: could not preserve previous log (errno %d), appending", errno);
    }
    int logHandle = open(engineLog.fileSystemRepresentation, O_WRONLY | O_CREAT | O_APPEND, 0644);
    if (logHandle >= 0) {
        dup2(logHandle, STDOUT_FILENO);
        dup2(logHandle, STDERR_FILENO);
        close(logHandle);
        fprintf(stderr, "NCLR engine start %s\n", NSDate.date.description.UTF8String);
        fflush(stderr);
    }
    // The engine's own mouseSensitivity still applies; this is the launcher's
    // extra multiplier for hardware-mouse look deltas.
    horizon_ios_set_mouse_look_sensitivity(input.mouseLookSensitivity);
    NCLRHardwareGameActive = YES;
    [[NCLRHardwareInput shared] start];
    if (NCLRKeyMouseSynthEnabled() && NCLRSynthRelayActive()) {
        [[NCLRKeyMouseSynthHost shared] start];
    }
    // The haptic tick only has an engine to read while a game runs, so the
    // launcher's own input watches do not need to wake the main thread 60
    // times a second.
    [[NCLRHardwareInput shared] startTouchHaptics];
    NCLRLog(@"engine start: resources=%@ display_hdr=%d refresh=%ld",
            resources.lastPathComponent, displayHDR, (long)screenLimit);
    if (NCLRLegacyTouchDispatch()) {
        NCLRLog(@"touch diag: engine entry dispatchDepth=%lu", (unsigned long)NCLRLegacyUIKitDispatchDepth);
    }
    if (nclr_direct_install) nclr_direct_install(NCLRInviteAction);
    id background = [NSNotificationCenter.defaultCenter
        addObserverForName:UIApplicationDidEnterBackgroundNotification
        object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) {
            if (!atomic_load(&NCLRGameRunning)) return;
            NCLRSetPressureForeground(false);
            NCLRBeginGameBackground();
        }];
    id foreground = [NSNotificationCenter.defaultCenter
        addObserverForName:UIApplicationWillEnterForegroundNotification
        object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) {
            if (!atomic_load(&NCLRGameRunning)) return;
            NCLRFinishGameBackground(NO);
            NCLRSetPressureForeground(true);
        }];
    NCLRPreviousMemoryExit = NO;
    atomic_store(&NCLRGameRunning, true);
    NCLRSetPressureForeground(true);
    NCLRLaunchProbeStart();
    // Pass the device size and estimated process limit before terrain workers start.
    // A zero estimate is unknown, as in the launch probe.
    int result = horizon_ios_run(resources.UTF8String, game.UTF8String);
    // A normal game exit during compilation is not a crash.
    if (result == 0) {
        [files removeItemAtPath:[NSHomeDirectory() stringByAppendingPathComponent:@"Library/Caches/nclr-pack-loading-v1"] error:nil];
    }
    NCLRStopGameMenu();
    [cadence.loading dismissLoading];
    cadence.loading = nil;
    unsetenv("NCLR_PHYSICAL_MIB");
    NCLRActiveGame = nil;
    NCLRRunningInstanceID = nil;
    [NCLRStore.shared captureSharedSettings];
    NCLRPauseGameServices();
    unsetenv("NCLR_LIMIT_MIB");
    NCLRLaunchProbeStop();
    [NSNotificationCenter.defaultCenter removeObserver:background];
    [NSNotificationCenter.defaultCenter removeObserver:foreground];
    unsetenv("NCLR_SHOW_TOUCH_CURSOR");
    unsetenv("NCLR_SHARED_CUSTOM_CURSOR");
    unsetenv("NCLR_VIRTUAL_CURSOR_PNG");
    unsetenv("NCLR_VIRTUAL_CURSOR_POINTS");
    unsetenv("NCLR_MENU_CURSOR_PNG");
    unsetenv("NCLR_MENU_CURSOR_SIZE_POINTS");
    unsetenv("HORIZON_IOS_TOUCH_CONTROLLER");
    NCLRLog(@"engine returned %d", result);
    NCLRHardwareGameActive = NO;
    [[NCLRKeyMouseSynthHost shared] stop];
    [NCLRHardwareInput.shared refreshPointerLock];
    [NCLRHardwareInput.shared stop];
    [NCLRGyro.shared stop];
    [NSNotificationCenter.defaultCenter removeObserver:cadence];
    cadence.display = nil;
    [display invalidate];
    unsetenv("HORIZON_SESSION_FILE");
    [files removeItemAtPath:sessionPath error:nil];
    [NCLRMultiplayerRoomsController finishRoom];
    launcherWindow.userInteractionEnabled = YES;
    [launcherWindow makeKeyAndVisible];
    return result;
}
@end

static NSArray<NSString *> *NCLRPackFiles(NSString *name, NSArray<NSString *> *extensions) {
    NSString *directory = [NCLRStore.shared resourceDirectoryNamed:name];
    NSFileManager *files = NSFileManager.defaultManager;
    NSMutableArray *matches = [NSMutableArray array];
    for (NSString *file in [files contentsOfDirectoryAtPath:directory error:nil]) {
        if ([file hasPrefix:@"."]) continue;
        BOOL folder = NO;
        if ([files fileExistsAtPath:[directory stringByAppendingPathComponent:file] isDirectory:&folder] &&
            (folder || [extensions containsObject:file.pathExtension.lowercaseString])) [matches addObject:file];
    }
    return matches;
}

// Re-check the live instance immediately before launch. The Swift page gives
// an itemised preflight before joining; this closes the race where a mod is
// disabled, removed or fails while the player is on the Home page.
static NSString *NCLRRoomValidateLiveMods(NSArray<NSDictionary *> *required) {
    NCLRStore *store = NCLRStore.shared;
    NSMutableSet<NSString *> *requiredIDs = [NSMutableSet set];
    for (NSDictionary *want in required) {
        NSString *identifier = NCLRString(want[@"id"]) ?: @"";
        NSString *version = NCLRString(want[@"version"]) ?: @"";
        NSString *side = NCLRString(want[@"side"]) ?: @"";
        [requiredIDs addObject:identifier];
        NCLRMod *installed = nil;
        NSInteger bestScore = -1;
        for (NCLRMod *candidate in store.mods) {
            if (![candidate.identifier isEqual:identifier]) continue;
            BOOL candidateSideOK = [side isEqual:@"both"] ? [candidate.side isEqual:@"both"]
                                                           : ![candidate.side isEqual:@"client"];
            NSInteger score = (candidate.enabled ? 8 : 0) + (candidateSideOK ? 4 : 0) +
                (!candidate.versionMismatch ? 2 : 0) + (!candidate.loadFailure.length ? 1 : 0);
            if (score > bestScore) { installed = candidate; bestScore = score; }
        }
        if (!installed) return [NSString stringWithFormat:@"缺少房主必需的模组 %@。", identifier];
        if (!installed.enabled) return [NSString stringWithFormat:@"房主必需的模组 %@ 尚未启用。", identifier];
        if (installed.versionMismatch)
            return [NSString stringWithFormat:@"无法验证模组 %@ 与当前游戏的兼容性，请更新或重新导入。", identifier];
        if (installed.loadFailure.length)
            return [NSString stringWithFormat:@"模组 %@ 加载失败：%@", identifier, installed.loadFailure];
        if (!installed.version.length || ![installed.version isEqual:version])
            return [NSString stringWithFormat:@"模组 %@ 版本不符：房主要求 %@，本地为 %@。",
                    identifier, version, installed.version.length ? installed.version : @"未知"];
        BOOL sideOK = [side isEqual:@"both"] ? [installed.side isEqual:@"both"]
                                             : ![installed.side isEqual:@"client"];
        if (!sideOK)
            return [NSString stringWithFormat:@"模组 %@ 的运行侧别不符：房主要求 %@，本地为 %@。",
                    identifier, side, installed.side];
    }
    for (NCLRMod *local in store.mods) {
        if (local.enabled && [local.side isEqual:@"both"] && !local.versionMismatch &&
            !local.loadFailure.length && ![requiredIDs containsObject:local.identifier])
            return [NSString stringWithFormat:@"本地额外启用了双端模组 %@，房主未加载它。", local.identifier];
    }
    return nil;
}

static NSString *NCLRRoomPrepareLaunch(NSString *gameHome, NSString *instanceID, NSString *gameVersion) {
    NCLRRoomLaunchCleanup();
    NSDictionary *pending = NCLRRoomPendingContext;
    if (!pending) return nil;
    NSDictionary *session = pending[@"session"];
    if (![pending[@"instanceHome"] isEqual:gameHome] || ![pending[@"instanceID"] isEqual:instanceID] ||
        (gameVersion.length && pending[@"gameVersion"] && ![pending[@"gameVersion"] isEqual:gameVersion])) {
        return @"联机房间属于创建或加入时所选的实例。请回到“联机”分页重新进入房间后再启动。";
    }
    if ([session[@"role"] isEqual:@"host"]) {
        NSString *world = session[@"world"];
        NSString *worldPath = [[gameHome stringByAppendingPathComponent:@"saves"]
            stringByAppendingPathComponent:world];
        BOOL directory = NO;
        if (!world.length || ![NSFileManager.defaultManager fileExistsAtPath:worldPath isDirectory:&directory] ||
            !directory)
            return [NSString stringWithFormat:@"房主选择的本地存档“%@”已不存在，无法启动联机房。", world ?: @""];
    } else if ([session[@"role"] isEqual:@"guest"]) {
        if (!NCLRRoomDigits(session[@"code"], 6)) return @"房主还没有打开世界，请回到联机大厅等待。";
        NSString *problem = NCLRRoomValidateLiveMods(session[@"required_mods"] ?: @[]);
        if (problem.length) return problem;
    } else {
        NCLRRoomSessionReset();
        return @"联机房间上下文无效，请回到“联机”分页重新进入。";
    }
    NSError *error = nil;
    NSData *data = [NSJSONSerialization dataWithJSONObject:session options:0 error:&error];
    NSString *path = NCLRRoomStatePath();
    if (!data.length || error ||
        ![data writeToFile:path options:NSDataWritingAtomic | NSDataWritingFileProtectionCompleteUntilFirstUserAuthentication error:&error] ||
        ![NSFileManager.defaultManager setAttributes:@{NSFilePosixPermissions: @0600}
                                           ofItemAtPath:path error:&error]) {
        [NSFileManager.defaultManager removeItemAtPath:path error:nil];
        return [NSString stringWithFormat:@"无法写入联机会话：%@", error.localizedDescription ?: @"请检查可用空间。"];
    }
    setenv("HORIZON_ROOM_STATE_FILE", path.fileSystemRepresentation, 1);
    return nil;
}

@interface NCLRHomeController : NCLRPageController
@property (nonatomic, copy) void (^onOpenPage)(NSInteger page);
@property (nonatomic) BOOL appearancePreview;
@property (nonatomic, strong) UIImage *customBackground;
@property (nonatomic, strong) UIImage *islandBackground;
@property (nonatomic, copy) NSString *sceneKey;
@property (nonatomic, strong) UIImageView *sceneView;
@property (nonatomic) CGRect sceneViewport;
- (void)refreshCounts;
@property (nonatomic, copy) NSString *prepareStatus;
@property (nonatomic) BOOL checkingAccount;
@property (nonatomic) BOOL launchScheduled;
@property (nonatomic, copy) NSString *launchAfterWasm;
@property (nonatomic, copy) NSString *validatedCommunityToken;
@property (nonatomic, strong) NSDate *communityValidationTime;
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

- (void)didMoveToParentViewController:(UIViewController *)parent {
    [super didMoveToParentViewController:parent];
    if (!parent) return;
    // Only the backdrop spans the window. Controls and transitions keep their content bounds.
    [NSLayoutConstraint activateConstraints:@[
        [self.sceneView.leadingAnchor constraintEqualToAnchor:parent.view.leadingAnchor],
        [self.sceneView.trailingAnchor constraintEqualToAnchor:parent.view.trailingAnchor],
        [self.sceneView.topAnchor constraintEqualToAnchor:parent.view.topAnchor],
        [self.sceneView.bottomAnchor constraintEqualToAnchor:parent.view.bottomAnchor],
    ]];
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    CGRect frame = self.sceneView.frame;
    if (CGRectIsEmpty(frame) || CGRectEqualToRect(frame, self.sceneViewport)) return;
    self.sceneViewport = frame;
    [self renderLandscape:frame];
}

- (void)showLandscape:(NSDictionary *)images {
    self.islandBackground = images[@"landscape"];
    if (!self.customBackground) self.sceneView.image = self.islandBackground;
    [self.pageContent updateValues:@{@"block": images[@"block"]}];
}

- (void)renderLandscape:(CGRect)frame {
    if (CGRectIsEmpty(frame)) return;
    CGFloat scale = MIN(960.0 / frame.size.height, 2400.0 / frame.size.width);
    int width = (int)round(frame.size.width * scale);
    int height = (int)round(frame.size.height * scale);
    int left = MAX(0, (int)round(-frame.origin.x * scale));
    int top = MAX(0, (int)round(-frame.origin.y * scale));
    NSString *jar = [NCLRDocuments() stringByAppendingPathComponent:@".nclr-cache/client.jar"];
    NSDictionary *attrs = [NSFileManager.defaultManager attributesOfItemAtPath:jar error:nil];
    NSString *key = [NSString stringWithFormat:@"%dx%d+%d+%d:%@:%@", width, height, left, top,
                     attrs[NSFileSize], attrs[NSFileModificationDate]];
    if ([self.sceneKey isEqual:key]) return;
    self.sceneKey = key;
    static NSCache *cache;
    static dispatch_queue_t queue;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        cache = [NSCache new];
        cache.countLimit = 1;
        queue = dispatch_queue_create("dev.nclr.sky-island", DISPATCH_QUEUE_SERIAL);
    });
    NSDictionary *hit = [cache objectForKey:key];
    if (hit) { [self showLandscape:hit]; return; }
    __weak typeof(self) weakSelf = self;
    dispatch_async(queue, ^{
        @autoreleasepool {
            if (!weakSelf) return;
            CGImageRef scene = NCLRCreateSkyIsland(jar, width, height, left, top, NO);
            CGImageRef icon = NCLRCreateSkyIsland(jar, 128, 128, 0, 0, YES);
            if (scene && icon) {
                NSDictionary *images = @{@"landscape": [UIImage imageWithCGImage:scene],
                                         @"block": [UIImage imageWithCGImage:icon]};
                [cache setObject:images forKey:key];
                dispatch_async(dispatch_get_main_queue(), ^{
                    if ([weakSelf.sceneKey isEqual:key]) [weakSelf showLandscape:images];
                });
            }
            if (scene) CGImageRelease(scene);
            if (icon) CGImageRelease(icon);
        }
    });
}

- (void)refreshCounts {
    NSUInteger enabled = 0;
    for (NCLRMod *mod in NCLRStore.shared.mods) if (mod.enabled) enabled++;
    [self.pageContent updateValues:@{
        @"modCount": @(enabled).stringValue,
        @"shaderCount": @(NCLRPackFiles(@"shaderpacks", @[@"zip", @"hshader"]).count).stringValue,
        @"packCount": @(NCLRPackFiles(@"resourcepacks", @[@"zip"]).count).stringValue,
    }];
}

- (void)viewDidLoad {
    [super viewDidLoad];
    NCLRStore *store = NCLRStore.shared;
    NCLRVersion *selected = store.selected;
    NCLRAuth *auth = NCLRAuth.shared;
    NSDictionary *account = auth.selectedAccount;
    NCLRPlayerStage *stage = [[NCLRPlayerStage alloc] initWithFrame:CGRectZero skyIsland:YES];

    self.prepareStatus = NCLRResourcePreparer.shared.preparing ? NCLRResourcePreparer.shared.lastLine : nil;
    __weak typeof(self) weakSelf = self;
    self.view.clipsToBounds = NO;
    self.sceneView = [[UIImageView alloc] init];
    self.sceneView.translatesAutoresizingMaskIntoConstraints = NO;
    self.sceneView.backgroundColor = [UIColor colorWithRed:0.55 green:0.79 blue:0.98 alpha:1];
    self.sceneView.isAccessibilityElement = NO;
    [self.view addSubview:self.sceneView];
    [self hostPage:@"home" values:@{
        @"title": selected.name ?: @"Native26.3",
        @"subtitle": store.javaNativeServer ? [NSString stringWithFormat:@"Fabric%@ · 单人及多人游戏", selected.gameVersion]
            : @"Native26.3 · 单人及多人游戏",
        @"playerView": stage,
        @"gameHome": store.instanceDirectory ?: @"",
        @"resourceHome": store.resourceHome ?: @"",
        @"gameVersion": selected.gameVersion ?: @"26.3",
        @"appearancePreview": @(self.appearancePreview),
        @"versionCount": [NSString stringWithFormat:@"%lu", (unsigned long)store.versions.count],
        @"rows": NCLRLauncherVersionRows(YES),
    } action:^(NSString *action, NSDictionary *values) {
        NCLRHomeController *home = weakSelf;
        if ([action isEqual:@"background"]) {
            home.customBackground = values[@"image"];
            home.sceneView.contentMode = home.customBackground ? UIViewContentModeScaleAspectFill : UIViewContentModeScaleToFill;
            home.sceneView.clipsToBounds = YES;
            home.sceneView.image = home.customBackground ?: home.islandBackground;
        } else if ([action isEqual:@"yaw"]) {
            [stage setPlayerYaw:[values[@"degrees"] doubleValue] * M_PI / 180.0];
        } else if (home.appearancePreview) {
            if ([action isEqual:@"closeEditor"]) [home.parentViewController dismissViewControllerAnimated:YES completion:nil];
        } else if ([action isEqual:@"launch"]) [home launchTapped];
        else if ([action isEqual:@"cancel"]) [home cancelLaunchPreparation];
        else if ([action isEqual:@"open"]) {
            NSInteger page = [values[@"page"] integerValue];
            if (page >= 1 && page <= 4 && home.onOpenPage) home.onOpenPage(page);
        } else if ([action isEqual:@"select"] && !NCLRResourcePreparer.shared.preparing) {
            NSUInteger index = [values[@"index"] unsignedIntegerValue];
            NCLRStore *library = NCLRStore.shared;
            if (index >= library.versions.count || library.selected == library.versions[index]) return;
            [library selectVersion:library.versions[index]];
            if (home.onDataChanged) home.onDataChanged();
        }
    }];
    [self refreshCounts];

    if ([account[@"type"] isEqual:@"msa"]) {
        NSDictionary *cached = NCLRReadAppearance(account[@"uuid"]);
        if (cached) [self loadStage:stage appearance:cached];
        __weak typeof(self) weakSelf = self;
        __weak NCLRPlayerStage *weakStage = stage;
        [auth refreshAppearance:^(NSDictionary *appearance) {
            if (![appearance isEqualToDictionary:cached] && weakStage) {
                [weakSelf loadStage:weakStage appearance:appearance];
            }
        }];
    } else if ([account[@"type"] isEqual:@"offline"]) {
        NSString *skinPath = NCLROfflineSkinPath(account);
        NSString *capePath = NCLRString(account[@"cape"]);
        UIImage *skin = skinPath.length ? [UIImage imageWithContentsOfFile:skinPath] : nil;
        UIImage *cape = capePath.length ? [UIImage imageWithContentsOfFile:capePath] : nil;
        BOOL slim = [NCLRString(account[@"skin"]) length] && [account[@"slim"] boolValue];
        [stage showSkin:skin cape:cape slim:slim];
    }
    if (self.appearancePreview) {
        [self.pageContent updateValues:@{@"launchTitle": @"启动游戏"}];
        return;
    }
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(wasmProgress:) name:NCLRWasmProgress object:nil];
    [center addObserver:self selector:@selector(prepareProgress:) name:NCLRPrepareProgressNotification object:nil];
    [center addObserver:self selector:@selector(prepareFinished:) name:NCLRPrepareFinishedNotification object:nil];
    [self updateLaunchControlsAnimated:NO];
    if (!NCLRActiveGame && [NSProcessInfo.processInfo.arguments containsObject:@"--nclr-autostart"]) {
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(1.5 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            [weakSelf launchTapped];
        });
    }
}

- (void)updateLaunchControlsAnimated:(BOOL)animated {
    NCLRResourcePreparer *preparer = NCLRResourcePreparer.shared;
    BOOL preparing = preparer.preparing;
    NSString *title = self.checkingAccount ? @"正在验证账号…"
        : NCLRActiveGame ? @"重新启动游戏" : @"启动游戏";
    if (preparing) {
        title = preparer.cancelRequested ? @"正在取消…"
            : preparer.cancellable ? @"正在下载游戏资源…" : @"正在组装游戏资源…";
    }
    NSString *status = self.prepareStatus ?: @"";
    if (self.launchAfterWasm && ![self.launchAfterWasm isEqual:NCLRInstanceHome()]) self.launchAfterWasm = nil;
    BOOL showDownload = preparing && !preparer.cancelRequested;
    BOOL showWasm = !preparing && !self.checkingAccount && NCLRWasmBusy();
    float progress = showDownload ? preparer.progressValue : 0;
    float wasmStep = 0;
    if (showWasm) {
        NSUInteger total = NCLRWasmFinished + NCLRWasmJobs.count + (NCLRWasmCurrent ? 1 : 0);
        // Only finished jobs fill the bar. The compiler has no per-file percentage.
        progress = (float)NCLRWasmFinished / (float)total;
        if (NCLRWasmCurrent) wasmStep = 1.0f / (float)total;
        status = [NSString stringWithFormat:@"正在预编译模组 · 已完成 %lu/%lu · %@",
                  (unsigned long)NCLRWasmFinished, (unsigned long)total,
                  [NCLRWasmCurrent[@"path"] lastPathComponent] ?: @"等待中"];
        title = self.launchAfterWasm ? @"取消自动启动" : @"预编译完成后启动";
    }
    [self.pageContent updateValues:@{
        @"memoryExit": @(NCLRPreviousMemoryExit),
        @"launchTitle": title, @"launchDisabled": @(preparing || self.checkingAccount || self.launchScheduled),
        @"progressVisible": @(showDownload || showWasm), @"cancelVisible": @(showDownload && preparer.cancellable),
        @"progress": @(progress), @"wasmStep": @(wasmStep), @"status": status, @"animate": @(animated),
    }];
}

- (void)cancelLaunchPreparation {
    [NCLRResourcePreparer.shared cancel];
    self.prepareStatus = @"正在取消，已下载的资源会保留";
    [self updateLaunchControlsAnimated:YES];
}

- (void)showAccountRequired:(NSString *)message {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"检查账号" message:message
                                                            preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    [alert addAction:[UIAlertAction actionWithTitle:@"前往账号" style:UIAlertActionStyleDefault
        handler:^(UIAlertAction *action) { if (self.onOpenAccount) self.onOpenAccount(); }]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)showLaunchError:(NSString *)message {
    self.prepareStatus = message;
    [self updateLaunchControlsAnimated:YES];
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"无法启动游戏" message:message
                                                           preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)wasmProgress:(NSNotification *)note {
    NSString *waiting = self.launchAfterWasm;
    if (waiting && !NCLRWasmBusy()) {
        self.launchAfterWasm = nil;
        if ([waiting isEqual:NCLRInstanceHome()] && self.viewIfLoaded.window && !self.presentedViewController &&
            UIApplication.sharedApplication.applicationState == UIApplicationStateActive) {
            [self launchTapped];
        }
    }
    [self updateLaunchControlsAnimated:YES];
}

- (void)launchTapped {
    if (self.launchAfterWasm) {
        self.launchAfterWasm = nil;
        [self updateLaunchControlsAnimated:YES];
        return;
    }
    if (self.launchScheduled || NCLRHardwareGameActive ||
        NCLRResourcePreparer.shared.preparing || self.checkingAccount) return;
    // Unwind the SwiftUI button and UIKit gesture handlers before entering
    // winit's nested run loop, including on hosts with a small main stack.
    self.launchScheduled = YES;
    [self updateLaunchControlsAnimated:NO];
    if (NCLRLegacyTouchDispatch()) {
        NCLRLog(@"touch diag: launch scheduled dispatchDepth=%lu", (unsigned long)NCLRLegacyUIKitDispatchDepth);
    }
    CFRunLoopRef runLoop = CFRunLoopGetMain();
    CFRunLoopPerformBlock(runLoop, kCFRunLoopDefaultMode, ^{
        self.launchScheduled = NO;
        [self updateLaunchControlsAnimated:NO];
        if (!self.viewIfLoaded.window || UIApplication.sharedApplication.applicationState != UIApplicationStateActive) return;
        [self launchGameIfReady];
    });
    CFRunLoopWakeUp(runLoop);
}

- (void)launchGameIfReady {
    [self launchGameWithVerifiedSeat:nil];
}

- (void)launchGameWithVerifiedSeat:(NSString *)verifiedSeat {
    if (NCLRHardwareGameActive || NCLRResourcePreparer.shared.preparing || self.checkingAccount) return;
    NCLRAuth *auth = NCLRAuth.shared;
    __block NSDictionary *account = auth.selectedAccount;
    NSString *type = account[@"type"];
    BOOL microsoft = [type isEqual:@"msa"];
    if (!account) {
        [self showAccountRequired:@"请先添加并选择一个游戏账号。"];
        return;
    }
    if (!microsoft && !([type isEqual:@"offline"] ? auth.canUseOfflineAccounts : auth.canUseAlternativeAccounts)) {
        [self showAccountRequired:NCLRMicrosoftRequiredMessage];
        return;
    }
    NSDictionary *offlineProfile = [type isEqual:@"offline"] ? account : nil;
    NSString *token = offlineProfile ? nil : NCLRReadAccountSecret(account[@"key"]);
    if (microsoft && (!token.length || NCLRTokenExpired(token))) {
        self.checkingAccount = YES;
        self.prepareStatus = @"正在续期登录…";
        [self updateLaunchControlsAnimated:YES];
        [auth refreshAccount:account completion:^(NSDictionary *renewed, NSError *error) {
            self.checkingAccount = NO;
            [self updateLaunchControlsAnimated:YES];
            if (!self.viewIfLoaded.window) return;
            if (error) {
                [self showAccountRequired:error.localizedDescription ?: @"登录续期失败，请重新登录。"];
                return;
            }
            if (![auth.selectedAccount[@"key"] isEqual:account[@"key"]]) return;
            account = renewed;
            if ([auth.uuid isEqual:account[@"uuid"]]) [auth loadMicrosoftAccount:account];
            [self launchTapped];
        }];
        return;
    }

    NSString *resources = [NCLRDocuments() stringByAppendingPathComponent:@"horizon-client/26.3"];
    NSFileManager *files = NSFileManager.defaultManager;
    NSArray<NSString *> *required = @[@"horizon-resources.json", @"assets/minecraft/sounds.json", @"assets/minecraft/sounds"];
    for (NSString *relative in required) {
        if (![files fileExistsAtPath:[resources stringByAppendingPathComponent:relative]]) {
            [self prepareResources];
            return;
        }
    }

    if ([type isEqual:@"yggdrasil"] &&
        (![self.validatedCommunityToken isEqual:token] || -self.communityValidationTime.timeIntervalSinceNow > 30)) {
        self.checkingAccount = YES;
        [self updateLaunchControlsAnimated:YES];
        NCLRCommunityRequest(account[@"api"], @"validate", @{@"accessToken": token},
            ^(NSInteger status, NSDictionary *response) {
            self.checkingAccount = NO;
            [self updateLaunchControlsAnimated:YES];
            if (!self.viewIfLoaded.window || ![auth.selectedAccount[@"key"] isEqual:account[@"key"]] ||
                ![NCLRReadAccountSecret(account[@"key"]) isEqual:token]) return;
            if (status == 401 || status == 403) {
                NCLRWriteAccountSecret(account[@"key"], nil);
                [self showAccountRequired:@"第三方登录已失效，请重新登录。"];
            } else if (status != 204) {
                [self showLaunchError:@"无法验证第三方会话，请检查网络或稍后重试。"];
            } else {
                self.validatedCommunityToken = token;
                self.communityValidationTime = NSDate.date;
                [self launchTapped];
            }
        });
        return;
    }

    if (NCLRActiveGame && !horizon_ios_launcher_parked()) {
        [self showLaunchError:@"上一局游戏尚未退出，请稍后重试。"];
        return;
    }

    // An instance switch will requeue its enabled mods. Do not make this
    // launch wait for pending downloads belonging to another instance.
    if (NCLRWasmJobs.count) {
        NSString *home = NCLRInstanceHome();
        NSIndexSet *other = [NCLRWasmJobs indexesOfObjectsPassingTest:
            ^BOOL(NSDictionary *job, NSUInteger idx, BOOL *stop) {
                NSString *dir = [job[@"path"] stringByDeletingLastPathComponent];
                return ![dir.stringByDeletingLastPathComponent isEqual:home];
            }];
        if (other.count) {
            [NCLRWasmJobs removeObjectsAtIndexes:other];
            NCLRWasmPump();
        }
    }
    // Never dispatch_sync to the compiler from UIKit. Resume through the normal
    // launch checks when the last job (including any failure) has returned.
    if (NCLRWasmBusy()) {
        self.launchAfterWasm = NCLRInstanceHome();
        [self updateLaunchControlsAnimated:YES];
        return;
    }
    // Check membership and the host's actual mod list after slow resource
    // preparation. A navigation or account change cancels this launch.
    NSString *seat = NCLRRoomActiveContext()[@"seat"];
    if (seat.length && ![verifiedSeat isEqual:seat]) {
        self.checkingAccount = YES;
        self.prepareStatus = @"正在核对联机房间和模组…";
        [self updateLaunchControlsAnimated:YES];
        [NCLRMultiplayerRoomsController verifyLaunch:^(NSString *problem) {
            self.checkingAccount = NO;
            self.prepareStatus = nil;
            [self updateLaunchControlsAnimated:YES];
            if (!self.viewIfLoaded.window || UIApplication.sharedApplication.applicationState != UIApplicationStateActive ||
                ![auth.selectedAccount[@"key"] isEqual:account[@"key"]]) return;
            if (problem.length) { [self showLaunchError:problem]; return; }
            if ([NCLRRoomActiveContext()[@"seat"] isEqual:seat]) [self launchGameWithVerifiedSeat:seat];
        }];
        return;
    }
    if (![NCLRStore.shared prepareRuntimeLinks]) {
        [self showLaunchError:@"无法打开实例目录，请检查文件权限和可用空间。"];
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
    // The engine owns options.txt and horizon-graphics.txt. Display cadence
    // is a hint for frame generation, independent of the player's FPS limit.
    NSString *game = [NCLRStore.shared instanceDirectory];
    NCLRCreateDirectory(game);
    NSString *roomProblem = NCLRRoomPrepareLaunch(game, NCLRStore.shared.selected.storageID,
                                                  NCLRStore.shared.selected.gameVersion ?: @"");
    if (roomProblem.length) {
        [self showLaunchError:roomProblem];
        return;
    }
    // The engine reads the wasm memory limit from horizon-mods.txt when it loads mods.
    if (!NCLRStoredWasmCap()) NCLRWriteWasmMemoryCap(NCLRWasmMemoryMib());
    NSInteger guestStack = NCLRGuestStackMiB();
    NCLRSetWasmStack();
    NCLRLog(@"WASM guest stack=%ld MiB, worker stack=%ld MiB", (long)guestStack, (long)guestStack + 8);
    NSString *sessionPath = [NSTemporaryDirectory() stringByAppendingPathComponent:@"nclr-session.json"];
    setenv("HORIZON_HOME", game.UTF8String, 1);
    NSString *menuFolder = NCLRGameMenuDirectory(game) ?: @"";
    NSString *menuContext = [NSString stringWithFormat:@"%@\n%@", offlineProfile[@"name"] ?: account[@"name"] ?: @"",
                             NCLRStore.shared.selected.gameVersion ?: @""];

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
        NSString *skinPath = NCLROfflineSkinPath(offlineProfile);
        if (skinPath.length > 0 && [files fileExistsAtPath:skinPath]) {
            setenv("HORIZON_OFFLINE_SKIN", skinPath.UTF8String, 1);
            setenv("HORIZON_OFFLINE_SKIN_MODEL",
                   [NCLRString(offlineProfile[@"skin"]) length] && [offlineProfile[@"slim"] boolValue] ? "slim" : "classic", 1);
        }
        NSString *capePath = NCLRString(offlineProfile[@"cape"]);
        if (capePath.length > 0 && [files fileExistsAtPath:capePath]) {
            setenv("HORIZON_OFFLINE_CAPE", capePath.UTF8String, 1);
        }
    } else {
        NSMutableDictionary *session = [@{
            @"name": account[@"name"], @"uuid": account[@"uuid"], @"access_token": token, @"user_type": type
        } mutableCopy];
        if (!microsoft) session[@"yggdrasil_api"] = account[@"api"];
        NSData *sessionData = [NSJSONSerialization dataWithJSONObject:session options:0 error:nil];
        if (![sessionData writeToFile:sessionPath options:NSDataWritingAtomic | NSDataWritingFileProtectionCompleteUntilFirstUserAuthentication error:nil] ||
            ![files setAttributes:@{NSFilePosixPermissions: @0600} ofItemAtPath:sessionPath error:nil]) {
            [files removeItemAtPath:sessionPath error:nil];
            [self showLaunchError:@"无法建立游戏会话，请检查设备可用空间。"];
            return;
        }
        setenv("HORIZON_SESSION_FILE", sessionPath.UTF8String, 1);
        unsetenv("HORIZON_PLAYER_NAME");
        NSDictionary *appearance = microsoft ? NCLRReadAppearance(account[@"uuid"]) : nil;
        NSString *skinPath = microsoft ? NCLRTextureCache(account[@"uuid"], @"skin.png") : nil;
        NSString *capePath = microsoft ? NCLRTextureCache(account[@"uuid"], @"cape.png") : nil;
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
    if (![NCLRStore.shared prepareGameSettings]) {
        unsetenv("HORIZON_SESSION_FILE");
        [files removeItemAtPath:sessionPath error:nil];
        NCLRRoomLaunchCleanup();
        [self showLaunchError:@"无法同步实例的游戏设置或资源配置，请检查文件权限和可用空间。"];
        return;
    }
    // No custom menu: pass the empty C string that clears the previous menu.
    char *activeMenu = horizon_ios_game_menu(
        NCLRStore.shared.javaNativeServer ? "activate-fabric" : "activate",
        menuFolder.length ? menuFolder.fileSystemRepresentation : "", menuContext.UTF8String);
    NSData *menuData = activeMenu ? [NSData dataWithBytes:activeMenu length:strlen(activeMenu)] : NSData.data;
    if (activeMenu) horizon_ios_free_string(activeMenu);
    const char *localSkin = getenv("HORIZON_OFFLINE_SKIN");
    [NCLRMenuRuntime configure:menuData root:menuFolder player:offlineProfile[@"name"] ?: account[@"name"] ?: @""
                       version:NCLRStore.shared.selected.gameVersion ?: @""
                          skin:localSkin ? [NSString stringWithUTF8String:localSkin] : @""
                        fabric:NCLRStore.shared.javaNativeServer];
    UIWindow *window = self.view.window;
    NCLRGameLoading *loading = [NCLRGameLoading new];
    __weak typeof(self) weakHome = self;
    loading.didReturn = ^{
        NCLRHomeController *home = weakHome;
        BOOL failed = horizon_ios_launcher_parked() == 2;
        home.prepareStatus = failed ? @"游戏启动失败，请检查模组和账号后重试。"
                                    : @"已返回启动器，可切换账号、模组和启动配置。";
        if (failed) [home showLaunchError:@"游戏启动失败，已释放本次会话。请检查模组、账号或启动配置后重试，详情见 engine.log。"];
        [home refreshCounts];
        [home updateLaunchControlsAnimated:NO];
    };
    NCLRWasmPaused = YES;
    self.launchScheduled = YES;
    [loading presentInScene:window.windowScene];
    [loading afterFirstFrame:^{
        self.launchScheduled = NO;
        if (!loading.overlay || !window.windowScene || self.viewIfLoaded.window != window ||
            window.windowScene.activationState != UISceneActivationStateForegroundActive) {
            NCLRStopGameMenu();
            [loading dismissLoading];
            [NCLRStore.shared captureSharedSettings];
            unsetenv("HORIZON_SESSION_FILE");
            [files removeItemAtPath:sessionPath error:nil];
            NCLRRoomLaunchCleanup();
            NCLRResumeWasmQueue();
            [self updateLaunchControlsAnimated:NO];
            return;
        }
        int result = [NCLRGameLaunchCoordinator runFromWindow:window resources:resources
                                                     gameHome:game sessionPath:sessionPath loading:loading];
        if (!NCLRHardwareGameActive) NCLRResumeWasmQueue();
        if (result == 5) {
            [self showLaunchError:@"无法为游戏主线程预留足够的栈空间。请关闭其他应用后重试，或尝试独立安装 NCLR。"];
        } else if (result == 6) {
            [self showLaunchError:@"游戏窗口暂时无法启动，请回到前台后重试。"];
        } else if (result != 0) {
            [self showLaunchError:@"引擎未接受启动请求，请重新登录或重新启动应用。"];
        }
    }];
}

- (void)prepareProgress:(NSNotification *)note {
    self.prepareStatus = note.userInfo[@"line"];
    [self updateLaunchControlsAnimated:YES];
}

- (void)prepareFinished:(NSNotification *)note {
    [self renderLandscape:self.sceneViewport];
    self.prepareStatus = [note.userInfo[@"status"] isEqual:@"资源准备完成"] ? nil : note.userInfo[@"status"];
    [self updateLaunchControlsAnimated:YES];
}

- (void)dealloc {
    [[NSNotificationCenter defaultCenter] removeObserver:self];
}

- (void)prepareResources {
    if (NCLRResourcePreparer.shared.preparing) return;
    self.prepareStatus = @"正在检查游戏资源…";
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

@interface NCLRVersionsController : NCLRPageController <UIDocumentPickerDelegate>
@property (nonatomic, weak) UIViewController *instanceEditor;
@property (nonatomic, strong) NSURL *pendingExportURL;
@end

@implementation NCLRVersionsController
- (void)viewDidLoad {
    [super viewDidLoad];
    NCLRResourcePreparer *preparer = NCLRResourcePreparer.shared;
    __weak typeof(self) weakSelf = self;
    [self hostPage:@"versions" values:@{
        @"rows": NCLRLauncherVersionRows(NO),
        @"progressVisible": @(preparer.preparing && !preparer.cancelRequested),
        @"status": preparer.lastLine ?: @"准备游戏资源", @"progress": @(preparer.progressValue),
        @"cancelEnabled": @(preparer.cancellable && !preparer.cancelRequested),
    } action:^(NSString *action, NSDictionary *values) {
        if ([action isEqual:@"add"]) [weakSelf addVersion];
        else if ([action isEqual:@"select"]) [weakSelf selectVersionAtIndex:[values[@"index"] integerValue]];
        else if ([action isEqual:@"edit"]) [weakSelf editVersionAtIndex:[values[@"index"] integerValue]];
        else if ([action isEqual:@"delete"]) [weakSelf deleteVersionAtIndex:[values[@"index"] integerValue]];
        else if ([action isEqual:@"move"]) [weakSelf moveVersionFrom:[values[@"from"] integerValue]
                                                                  to:[values[@"to"] integerValue]];
        else if ([action isEqual:@"cancel"]) [weakSelf cancelPrepareTapped];
    }];
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(prepareProgress:) name:NCLRPrepareProgressNotification object:nil];
    [center addObserver:self selector:@selector(prepareFinished:) name:NCLRPrepareFinishedNotification object:nil];
}

- (void)prepareProgress:(NSNotification *)note {
    NCLRResourcePreparer *preparer = NCLRResourcePreparer.shared;
    [self.pageContent updateValues:@{@"progressVisible": @YES,
        @"status": note.userInfo[@"line"] ?: @"准备游戏资源", @"progress": @(preparer.progressValue),
        @"cancelEnabled": @(preparer.cancellable)}];
}

- (void)prepareFinished:(NSNotification *)note {
    [self.pageContent updateValues:@{@"progressVisible": @NO, @"cancelEnabled": @YES}];
}

- (void)dealloc {
    [[NSNotificationCenter defaultCenter] removeObserver:self];
}

- (void)cancelPrepareTapped {
    [[NCLRResourcePreparer shared] cancel];
    [self.pageContent updateValues:@{@"progressVisible": @NO, @"cancelEnabled": @NO}];
}

- (void)addVersion {
    [self presentInstanceEditor:nil];
}

- (void)presentInstanceEditor:(NCLRVersion *)version {
    UIImage *instanceIcon = nil;
    if (version) {
        NSString *iconPath = [[[NCLRStore.shared.versionsDirectory
            stringByAppendingPathComponent:version.identifier]
            stringByAppendingPathComponent:@"icon.png"] copy];
        instanceIcon = [UIImage imageWithContentsOfFile:iconPath];
    }
    // Preview the same local texture as Play. The editor never adds an
    // account path to its document or to the set of exportable assets.
    NSDictionary *account = NCLRAuth.shared.selectedAccount;
    BOOL offline = [account[@"type"] isEqual:@"offline"];
    BOOL microsoft = [account[@"type"] isEqual:@"msa"];
    NSDictionary *skin = microsoft ? NCLRActiveTexture(NCLRReadAppearance(account[@"uuid"]), @"skins") : nil;
    NSString *previewSkin = offline ? NCLROfflineSkinPath(account)
                                   : (skin ? NCLRTextureCache(account[@"uuid"], @"skin.png") : nil);
    BOOL slim = offline ? (NCLRString(account[@"skin"]).length && [account[@"slim"] boolValue]) : NCLRSkinIsSlim(skin);
    NSDictionary *values = @{
        @"editing": @(version != nil),
        @"name": version.name ?: @"",
        @"profile": version.javaProfile.length ? [NSString stringWithFormat:@"fabric%@", version.javaProfile]
                                                : @"native26.3",
        @"useSharedResources": @(version ? version.useSharedResources : YES),
        @"useSharedKeymap": @(version ? version.useSharedKeymap : YES),
        @"useSharedGameSettings": @(version.useSharedGameSettings),
        @"icon": instanceIcon ?: [NSNull null],
        @"menuPreviewSkin": previewSkin ?: @"",
        @"menuPreviewSlim": @(slim),
        @"menuRoot": (version && [NCLRStore.shared ownsInstanceDirectory:version])
            ? (NCLRGameMenuDirectory([NCLRStore.shared.versionsDirectory stringByAppendingPathComponent:version.identifier]) ?: @"") : @"",
    };
    __weak typeof(self) weakSelf = self;
    UIViewController *editor = [NCLRLauncherPageContent makeInstanceEditorWithValues:values
        colors:NCLRLauncherPageColors()
        action:^(NSString *action, NSDictionary *values) {
            NCLRVersionsController *controller = weakSelf;
            if (!controller) return;
            if (!version && [action isEqual:@"importPack"]) {
                [controller importPackTapped];
                return;
            }
            if ([action isEqual:@"exportPack"]) {
                [controller exportPackForVersion:version
                              compatibilityMode:[values[@"compatibilityMode"] boolValue]];
                return;
            }
            if (![action isEqual:@"saveInstance"]) return;
            [controller saveInstance:values editing:version];
        }];
    editor.modalPresentationStyle = UIModalPresentationPageSheet;
    self.instanceEditor = editor;
    [self presentViewController:editor animated:YES completion:nil];
}

- (void)importPackTapped {
    UTType *packType = [UTType typeWithIdentifier:@"dev.zrxmaxlnx.nclrpack"] ?: UTTypeData;
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initForOpeningContentTypes:@[packType] asCopy:YES];
    picker.delegate = self;
    [self.instanceEditor presentViewController:picker animated:YES completion:nil];
}

- (void)showPackProgress:(NSString *)title work:(id (^)(NSError **))work
                 finish:(void (^)(id result))finish {
    UIViewController *editor = self.instanceEditor;
    if (!editor || editor.presentedViewController) return;
    UIAlertController *progress = [UIAlertController alertControllerWithTitle:title message:nil
        preferredStyle:UIAlertControllerStyleAlert];
    [editor presentViewController:progress animated:YES completion:^{
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            NSError *error = nil;
            id result = work(&error);
            dispatch_async(dispatch_get_main_queue(), ^{
                [progress dismissViewControllerAnimated:YES completion:^{
                    if (result) {
                        finish(result);
                    } else {
                        NSString *message = [error.domain isEqual:@"NCLRInstancePack"]
                            ? error.localizedDescription : @"请检查文件和剩余空间后重试。";
                        [self showInstanceError:message];
                    }
                }];
            });
        });
    }];
}

- (void)exportPackForVersion:(NCLRVersion *)version compatibilityMode:(BOOL)compatibilityMode {
    if (!version || ![self canModifyInstance:version]) return;
    NCLRStore *store = NCLRStore.shared;
    if (![store ownsInstanceDirectory:version]) {
        [self showInstanceError:@"无法读取这个实例。"];
        return;
    }
    NSString *home = [store.versionsDirectory stringByAppendingPathComponent:version.identifier];
    NSDictionary *instance = version.dictionary;
    [self showPackProgress:@"正在导出…" work:^id(NSError **error) {
        return NCLRCreateInstancePack(home, NCLRDocuments(), instance, compatibilityMode,
                                      NCLRLocalModInfo, NCLRReadGameMenu, error);
    } finish:^(NSURL *pack) {
        self.pendingExportURL = pack;
        UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
            initForExportingURLs:@[pack] asCopy:YES];
        picker.delegate = self;
        [self.instanceEditor presentViewController:picker animated:YES completion:nil];
    }];
}

- (void)importPackAtURL:(NSURL *)url {
    if (!url) return;
    if (![url.pathExtension.lowercaseString isEqual:@"nclrpack"]) {
        [self showInstanceError:@"请选择 NCLR 整合包。"];
        return;
    }
    NSString *stage = [NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString];
    NSString *java = NCLRStore.shared.selected.javaProfile;
    NSString *fallback = java.length ? [@"fabric" stringByAppendingString:java] : @"native26.3";
    [self showPackProgress:@"正在导入…" work:^id(NSError **error) {
        BOOL scoped = [url startAccessingSecurityScopedResource];
        NSDictionary *info = NCLRStageInstancePack(url, stage, fallback, NCLRLocalModInfo, NCLRReadGameMenu, error);
        if (scoped) [url stopAccessingSecurityScopedResource];
        return info;
    } finish:^(NSDictionary *info) {
        if (![NCLRStore.shared installInstancePack:info stagedAt:stage]) {
            [NSFileManager.defaultManager removeItemAtPath:stage error:nil];
            [self showInstanceError:@"无法创建实例，请检查剩余空间。"];
            return;
        }
        [self.instanceEditor dismissViewControllerAnimated:YES completion:^{
            [self.pageContent updateValues:@{@"rows": NCLRLauncherVersionRows(NO)}];
            if (info[@"menuNote"]) {
                UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"整合包已导入"
                    message:info[@"menuNote"] preferredStyle:UIAlertControllerStyleAlert];
                [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
                [self presentViewController:alert animated:YES completion:nil];
            }
        }];
    }];
}

- (void)clearPackExport {
    if (!self.pendingExportURL) return;
    [NSFileManager.defaultManager removeItemAtURL:self.pendingExportURL.URLByDeletingLastPathComponent error:nil];
    self.pendingExportURL = nil;
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller
    didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    if (self.pendingExportURL) {
        [self clearPackExport];
        return;
    }
    // Providers differ on whether they call the delegate before or after
    // dismissal. Wait for the editor to be free before presenting progress.
    void (^begin)(void) = ^{
        dispatch_async(dispatch_get_main_queue(), ^{ [self importPackAtURL:urls.firstObject]; });
    };
    if (controller.isBeingDismissed && [controller.transitionCoordinator animateAlongsideTransition:nil
        completion:^(__unused id<UIViewControllerTransitionCoordinatorContext> context) { begin(); }]) return;
    if (controller.presentingViewController && !controller.isBeingDismissed) {
        [controller dismissViewControllerAnimated:YES completion:begin];
    } else {
        begin();
    }
}

- (void)documentPickerWasCancelled:(UIDocumentPickerViewController *)controller {
    [self clearPackExport];
}

- (void)showInstanceError:(NSString *)message {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"无法完成操作" message:message
        preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleCancel handler:nil]];
    [(self.instanceEditor ?: self) presentViewController:alert animated:YES completion:nil];
}

- (BOOL)canModifyInstance:(NCLRVersion *)version {
    if ([version.storageID isEqual:NCLRRunningInstanceID]) {
        [self showInstanceError:@"该实例仍在运行，请先返回启动器。"];
        return NO;
    }
    if (![NCLRStore.shared captureSharedSettings]) {
        [self showInstanceError:@"上次游戏设置尚未保存，请检查文件和可用空间后重试。"];
        return NO;
    }
    NSString *home = [NCLRStore.shared.versionsDirectory stringByAppendingPathComponent:version.identifier];
    if ([NCLRDownloadCenterController hasPendingInstallForHome:home] || [NCLRSemanticReview isBusyForHome:home]) {
        [self showInstanceError:@"该实例还有下载或转换任务。请等待任务完成或取消后重试。"];
        return NO;
    }
    return YES;
}

- (void)saveInstance:(NSDictionary *)values editing:(NCLRVersion *)editing {
    if (editing && ![self canModifyInstance:editing]) return;
    NSString *name = NCLRString(values[@"name"]);
    NSString *profile = NCLRString(values[@"profile"]) ?: @"native26.3";
    BOOL sharedResources = [values[@"useSharedResources"] boolValue];
    BOOL sharedKeymap = [values[@"useSharedKeymap"] boolValue];
    BOOL sharedGameSettings = [values[@"useSharedGameSettings"] boolValue];
    UIImage *icon = [values[@"icon"] isKindOfClass:UIImage.class] ? values[@"icon"] : nil;
    BOOL success = editing
        ? [NCLRStore.shared updateVersion:editing name:name profile:profile sharedResources:sharedResources
                              sharedKeymap:sharedKeymap sharedGameSettings:sharedGameSettings icon:icon menu:values[@"menu"]]
        : [NCLRStore.shared addVersionNamed:name profile:profile sharedResources:sharedResources
                              sharedKeymap:sharedKeymap sharedGameSettings:sharedGameSettings icon:icon menu:values[@"menu"]] != nil;
    if (!success) {
        [self showInstanceError:@"实例名称不能以点开头、包含斜杠或冒号。请检查名称、目录和可用空间。"];
        return;
    }
    [self dismissViewControllerAnimated:YES completion:^{
        [self.pageContent updateValues:@{@"rows": NCLRLauncherVersionRows(NO)}];
    }];
}

- (void)editVersionAtIndex:(NSInteger)index {
    if (index < 0 || index >= (NSInteger)NCLRStore.shared.versions.count) return;
    NCLRVersion *version = NCLRStore.shared.versions[index];
    if (![self canModifyInstance:version]) return;
    [self presentInstanceEditor:version];
}

- (void)deleteVersionAtIndex:(NSInteger)index {
    if (index < 0 || index >= (NSInteger)NCLRStore.shared.versions.count) return;
    NCLRVersion *version = NCLRStore.shared.versions[index];
    if (![self canModifyInstance:version]) return;
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"删除实例？"
        message:[NSString stringWithFormat:@"将删除「%@」目录中的存档、模组、原始 JAR、独立资源和按键配置。共享文件会保留。此操作不可恢复。", version.name]
        preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    [alert addAction:[UIAlertAction actionWithTitle:@"删除" style:UIAlertActionStyleDestructive handler:^(UIAlertAction *action) {
        if (![self canModifyInstance:version]) return;
        if (![NCLRStore.shared deleteVersion:version]) {
            [self showInstanceError:@"无法安全删除实例目录，已保留实例记录。"];
            return;
        }
        [self.pageContent updateValues:@{@"rows": NCLRLauncherVersionRows(NO)}];
    }]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)moveVersionFrom:(NSInteger)from to:(NSInteger)to {
    if (from < 0 || to < 0 || from == to) return;
    [NCLRStore.shared moveVersionFrom:(NSUInteger)from to:(NSUInteger)to];
    [self.pageContent updateValues:@{@"rows": NCLRLauncherVersionRows(NO)}];

}

- (void)selectVersionAtIndex:(NSInteger)index {
    if (index < 0 || index >= (NSInteger)NCLRStore.shared.versions.count) {
        return;
    }
    [NCLRStore.shared selectVersion:NCLRStore.shared.versions[index]];
    [self.pageContent updateValues:@{@"rows": NCLRLauncherVersionRows(NO)}];

}
@end

@interface NCLRModsController : NCLRPageController <UIDocumentPickerDelegate>
@property (nonatomic, copy) NSSet<NSString *> *versionWarnings;
@property (nonatomic, copy) NSString *importKind;
@property (nonatomic, copy) NSString *importHome;
@property (nonatomic, copy) NSString *importProfile;
- (void)importModOfKind:(NSString *)kind;
@end

@implementation NCLRModsController
- (void)viewDidLoad {
    [super viewDidLoad];
    [NCLRStore.shared reloadMods];
    __weak typeof(self) weakSelf = self;
    [self hostPage:@"mods" values:@{
        @"title": @"模组",
        @"javaProfile": NCLRStore.shared.javaNativeProfile ?: @"",
        @"empty": NCLRStore.shared.javaNativeServer
            ? [NSString stringWithFormat:@"点击右上角导入 .hmod 或 Fabric %@ JAR。导入后会在本机分析兼容性，玩法由服务器处理。",
                NCLRStore.shared.javaNativeProfile]
            : @"点击右上角导入 .hmod 模组。",
        @"refusals": NCLRWasmRefusalText() ?: @"",
        @"rows": [self modRows],
    } action:^(NSString *action, NSDictionary *values) {
        if ([action isEqual:@"import"]) [weakSelf importMod];
        else if ([action isEqual:@"reloadJars"]) [weakSelf reloadJars];
        else if ([action isEqual:@"semantic"]) [weakSelf showConversionReport:@[]];
        else if ([action isEqual:@"download"]) [weakSelf downloadTapped];
        else if ([action isEqual:@"details"]) [weakSelf showModAtIndex:[values[@"index"] integerValue]];
        else if ([action isEqual:@"delete"] && values[@"id"]) [weakSelf confirmDeleteModPaths:@[values[@"id"]]];
        else if ([action isEqual:@"deleteSelectedMods"]) [weakSelf confirmDeleteModPaths:values[@"ids"]];
        else if ([action isEqual:@"toggle"]) [weakSelf setModAtIndex:[values[@"index"] integerValue]
                                                            enabled:[values[@"enabled"] boolValue]];
    }];

    if (NCLRStore.shared.mods.count) {
        NCLRCommunityCoreRequest(NCLRInstanceHome(), @{@"op": @"inventory"}, ^(NSDictionary *result, __unused NSString *error) {
            NCLRModsController *page = weakSelf;
            NSArray *ids = result[@"versionMismatchIds"];
            if (!page || ![ids isKindOfClass:NSArray.class]) return;
            page.versionWarnings = [NSSet setWithArray:ids];
            [page.pageContent updateValues:@{@"rows": [page modRows]}];
        });
    }
}

- (void)reloadJars {
    NSString *home = NCLRInstanceHome();
    NSString *profile = NCLRStore.shared.javaNativeProfile;
    if (!profile.length || self.presentedViewController) return;
    BOOL busy = [NCLRSemanticReview isBusyForHome:home] || [NCLRDownloadCenterController hasPendingInstallForHome:home];
    UIAlertController *confirm = [UIAlertController alertControllerWithTitle:busy ? @"模组任务进行中" : @"从原始 JAR 重载？"
        message:busy ? @"请等待当前转换或安装完成。" : @"重新转换当前版本已安装的全部 JAR，保留启用状态、原始文件和日志。旧的 AI 结果将失效，随后重新分析已启用的模组。"
        preferredStyle:UIAlertControllerStyleAlert];
    [confirm addAction:[UIAlertAction actionWithTitle:busy ? @"好" : @"取消" style:UIAlertActionStyleCancel handler:nil]];
    if (!busy) [confirm addAction:[UIAlertAction actionWithTitle:@"重载" style:UIAlertActionStyleDefault handler:^(UIAlertAction *action) {
        if (![home isEqual:NCLRInstanceHome()] || ![profile isEqual:NCLRStore.shared.javaNativeProfile]) return;
        UIAlertController *progress = [UIAlertController alertControllerWithTitle:@"正在重载 JAR…" message:@"正在核对原件并重新生成转换包" preferredStyle:UIAlertControllerStyleAlert];
        [self presentViewController:progress animated:YES completion:^{
            [NCLRSemanticReview reloadHome:home profile:profile completion:^(NSString *problem) {
                [progress dismissViewControllerAnimated:YES completion:^{
                    if (![home isEqual:NCLRInstanceHome()] || ![profile isEqual:NCLRStore.shared.javaNativeProfile]) return;
                    [NCLRStore.shared reloadMods];
                    [self.pageContent updateValues:@{@"rows":[self modRows]}];
                    if (!problem) { [self showConversionReport:@[]]; return; }
                    UIAlertController *error = [UIAlertController alertControllerWithTitle:@"重载失败" message:problem preferredStyle:UIAlertControllerStyleAlert];
                    [error addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
                    [self presentViewController:error animated:YES completion:nil];
                }];
            }];
        }];
    }]];
    [self presentViewController:confirm animated:YES completion:nil];
}

- (void)showConversionReport:(NSArray<NSString *> *)failures {
    NSString *profile = NCLRStore.shared.javaNativeProfile;
    if (!profile.length || self.presentedViewController) return;
    NSString *home = NCLRInstanceHome();
    __weak typeof(self) weakSelf = self;
    UIViewController *controller = [NCLRSemanticReview controllerWithHome:home
        profile:profile failures:failures accent:NCLRConversionAccent() action:^(NSString *kind) {
            if (![@[@"report", @"jar"] containsObject:kind] || [NCLRSemanticReview isBusyForHome:home]) return;
            [weakSelf dismissViewControllerAnimated:YES completion:^{
                if ([home isEqual:NCLRInstanceHome()] && [profile isEqual:NCLRStore.shared.javaNativeProfile]) {
                    [weakSelf importModOfKind:kind];
                }
            }];
        }];
    [self presentViewController:controller animated:YES completion:nil];
}

- (NSArray *)modRows {
    NSMutableArray *rows = [NSMutableArray array];
    [NCLRStore.shared.mods enumerateObjectsUsingBlock:^(NCLRMod *mod, NSUInteger index, BOOL *stop) {
        NSString *detail = [NSString stringWithFormat:@"%@/%@ · %llu KB",
                            mod.path.stringByDeletingLastPathComponent.lastPathComponent, mod.name, mod.size / 1024];
        BOOL warning = mod.versionMismatch || [self.versionWarnings containsObject:mod.identifier];
        NSString *title = mod.jarProfile ? [mod.name.stringByDeletingPathExtension stringByAppendingString:@" · JAR"] : mod.name;
        if (mod.stateDeclaration) title = @"Fabric 方块状态声明";
        else if (mod.stateReport) title = @"Fabric 方块状态报告";
        [rows addObject:@{@"id": mod.path, @"title": title, @"detail": detail,
                          @"path": mod.path, @"version": mod.version ?: @"", @"kind": @"mods",
                          @"modID": mod.identifier ?: @"", @"side": mod.side ?: @"",
                          @"revision": @(mod.modified), @"bytes": @(mod.size),
                          @"converted": @(mod.jarProfile), @"stateReport": @(mod.stateReport || mod.stateDeclaration),
                          @"warning": @(warning), @"index": @(index), @"enabled": @(mod.enabled)}];
    }];
    return rows;
}

- (void)importMod { [self importModOfKind:@"all"]; }

- (void)importModOfKind:(NSString *)kind {
    self.importKind = kind;
    self.importHome = NCLRInstanceHome();
    self.importProfile = NCLRStore.shared.javaNativeProfile ?: @"";
    UTType *hmod = [UTType typeWithFilenameExtension:@"hmod"];
    if (!hmod) return;
    UTType *jar = NCLRStore.shared.javaNativeServer ? [UTType typeWithFilenameExtension:@"jar"] : nil;
    UTType *table = [NCLRStore.shared.javaNativeProfile isEqual:@"1.21.1"]
        ? [UTType typeWithFilenameExtension:@"tsv"] : nil;
    UTType *declaration = jar ? UTTypeJSON : nil;
    NSArray<UTType *> *types = jar ? (table ? @[hmod, jar, table, declaration] : @[hmod, jar, declaration]) : @[hmod];
    if ([kind isEqual:@"report"] && jar) types = table ? @[hmod, table, declaration] : @[hmod, declaration];
    if ([kind isEqual:@"jar"] && jar) types = @[jar];
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initForOpeningContentTypes:types asCopy:YES];
    picker.delegate = self;
    picker.allowsMultipleSelection = ![kind isEqual:@"report"];
    [self presentViewController:picker animated:YES completion:nil];
}

- (void)downloadTapped {
    if (self.onOpenDownload) self.onOpenDownload(0);
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller
    didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    if (!urls.count) return;
    // Wait for the document picker to leave before presenting progress.
    if (controller.isBeingDismissed && [controller.transitionCoordinator
        animateAlongsideTransition:nil completion:^(__unused id<UIViewControllerTransitionCoordinatorContext> context) {
            [self importModFiles:urls];
        }]) return;
    if (self.presentedViewController == controller) {
        [controller dismissViewControllerAnimated:YES completion:^{ [self importModFiles:urls]; }];
    } else {
        [self importModFiles:urls];
    }
}

- (void)documentPickerWasCancelled:(UIDocumentPickerViewController *)controller {
    if ([self.importKind isEqual:@"all"]) return;
    [controller dismissViewControllerAnimated:YES completion:^{ [self showConversionReport:@[]]; }];
}

- (void)importModFiles:(NSArray<NSURL *> *)urls {
    if (![self.importHome isEqual:NCLRInstanceHome()] ||
        ![self.importProfile isEqual:(NCLRStore.shared.javaNativeProfile ?: @"")]) return;
    NSString *kind = self.importKind;
    BOOL java = NCLRStore.shared.javaNativeServer;
    UIAlertController *progress = [UIAlertController alertControllerWithTitle:@"正在导入模组"
        message:nil preferredStyle:UIAlertControllerStyleAlert];
    [self presentViewController:progress animated:YES completion:^{
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            NSMutableDictionary<NSString *, NSString *> *installed = [NSMutableDictionary dictionary];
            NSMutableArray<NSString *> *failures = [NSMutableArray array];
            NSMutableArray<NSURL *> *ordinary = [NSMutableArray array];
            NSMutableArray<NSURL *> *reports = [NSMutableArray array];
            BOOL analyze = ![kind isEqual:@"all"];
            for (NSURL *url in urls) {
                NSString *ext = url.pathExtension.lowercaseString;
                BOOL report = [ext isEqual:@"tsv"] || [ext isEqual:@"json"];
                if ([ext isEqual:@"hmod"]) {
                    NSDictionary *info = NCLRLocalModInfo(url.path);
                    report = [info[@"stateReport"] boolValue] || [info[@"stateDeclaration"] boolValue];
                }
                if (([kind isEqual:@"report"] && !report) || ([kind isEqual:@"jar"] && ![ext isEqual:@"jar"])) {
                    [failures addObject:[kind isEqual:@"report"] ? @"请选择状态报告 HMOD、nclr-states.tsv 或方块状态声明（.json）。" : @"请选择原始 JAR。"];
                    continue;
                }
                analyze |= java && (report || [ext isEqual:@"json"] || [ext isEqual:@"jar"]);
                [(report ? reports : ordinary) addObject:url];
            }
            if (reports.count > 1) {
                [failures addObject:@"一次只可导入一份状态报告或声明。已保留当前状态报告或声明。"];
                [reports removeAllObjects];
            }
            NSUInteger index = 0;
            for (NSURL *url in [ordinary arrayByAddingObjectsFromArray:reports]) {
                // A report must see the newly imported JARs even when selected first.
                if (url == reports.firstObject && installed.count) {
                    NSMutableSet *ids = [NSMutableSet set];
                    for (NSString *path in installed) {
                        NSDictionary *info = NCLRLocalModInfo(path);
                        if ([info[@"jarProfile"] boolValue] && info[@"id"]) [ids addObject:info[@"id"]];
                    }
                    if (!NCLRUpdateModSwitches(ids, @YES, nil)) {
                        [failures addObject:@"无法启用新模组，已保留当前状态报告。"];
                        continue;
                    }
                }
                @autoreleasepool {
                    NSString *status = [NSString stringWithFormat:@"%lu / %lu\n%@",
                        (unsigned long)++index, (unsigned long)urls.count, url.lastPathComponent];
                    dispatch_async(dispatch_get_main_queue(), ^{ progress.message = status; });
                    NSString *error = nil;
                    NSString *path = [NCLRStore.shared importModAtURL:url error:&error];
                    if (path) {
                        installed[path] = url.lastPathComponent;
                    } else {
                        [failures addObject:[NSString stringWithFormat:@"%@ · %@",
                            url.lastPathComponent, error ?: @"无法导入"]];
                    }
                }
            }
            dispatch_async(dispatch_get_main_queue(), ^{
                [self finishModImport:installed failures:failures progress:progress analyze:analyze];
            });
        });
    }];
}

- (void)finishModImport:(NSMutableDictionary<NSString *, NSString *> *)installed
               failures:(NSMutableArray<NSString *> *)failures
               progress:(UIAlertController *)progress
                analyze:(BOOL)analyze {
    // Scan the directory once for the whole batch. Repeated files enable one mod.
    NSUInteger imported = 0;
    if (installed.count) {
        [NCLRStore.shared reloadMods];
        for (NCLRMod *mod in NCLRStore.shared.mods) {
            if (!installed[mod.path]) continue;
            [NCLRStore.shared setMod:mod enabled:YES];
            [installed removeObjectForKey:mod.path];
            if (mod.enabled) imported++;
            else [failures addObject:[mod.name stringByAppendingString:@" · 无法启用，请检查模组配置"]];
        }
        for (NSString *file in installed.allValues) {
            [failures addObject:[file stringByAppendingString:@" · 无法读取导入的模组"]];
        }
        [self.pageContent updateValues:@{@"rows": [self modRows]}];
    }
    [progress dismissViewControllerAnimated:YES completion:^{
        if (analyze) {
            [self showConversionReport:failures];
            return;
        }
        if (!failures.count) return;
        NSString *title = imported ? [NSString stringWithFormat:@"已导入 %lu 个模组，%lu 个文件失败",
            (unsigned long)imported, (unsigned long)failures.count] : @"导入失败";
        UIAlertController *alert = [UIAlertController alertControllerWithTitle:title
            message:[failures componentsJoinedByString:@"\n"] preferredStyle:UIAlertControllerStyleAlert];
        [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
        [self presentViewController:alert animated:YES completion:nil];
    }];
}

- (void)showModAtIndex:(NSInteger)index {
    if (index < 0 || index >= (NSInteger)NCLRStore.shared.mods.count) return;
    NCLRMod *mod = NCLRStore.shared.mods[index];
    NSMutableString *details = [NSMutableString stringWithFormat:@"%@\n%llu KB",
        mod.path, mod.size / 1024];
    if (mod.identifier.length) [details appendFormat:@"\nID：%@", mod.identifier];
    if (mod.versionMismatch) {
        [details appendString:@"\n\n这个模组按另一个客户端版本构建，加载时可能被拒绝。"];
    }
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:mod.name
        message:details preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)confirmDeleteModPaths:(NSArray<NSString *> *)paths {
    if (!paths.count) return;
    NCLRStore *store = NCLRStore.shared;
    NSSet *wanted = [NSSet setWithArray:paths];
    NSMutableArray<NCLRMod *> *selected = [NSMutableArray array];
    NSMutableArray<NSString *> *names = [NSMutableArray array];
    // Only resolve paths against this page's inventory. Never delete a path from the UI directly.
    for (NCLRMod *mod in store.mods) {
        if (![wanted containsObject:mod.path]) continue;
        [selected addObject:mod];
        if (names.count < 5) [names addObject:mod.name];
    }
    if (selected.count != wanted.count) {
        [self.pageContent updateValues:@{@"rows": [self modRows]}];
        return;
    }
    NSString *version = store.selectedVersion;
    NSString *title = selected.count == 1 ? @"删除模组？" :
        [NSString stringWithFormat:@"删除所选的 %lu 个模组？", (unsigned long)selected.count];
    NSMutableString *message = [[names componentsJoinedByString:@"\n"] mutableCopy];
    if (selected.count > names.count) [message appendFormat:@"\n另有 %lu 个模组", (unsigned long)(selected.count - names.count)];
    [message appendFormat:@"\n\n仅从实例「%@」移除。", store.selected.name];
    [message appendString:@"\n\n移除模组可能导致相关存档内容丢失，请先备份存档。"];
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:title message:message
        preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    [alert addAction:[UIAlertAction actionWithTitle:@"删除" style:UIAlertActionStyleDestructive handler:^(UIAlertAction *action) {
        if (![version isEqual:store.selectedVersion]) return;
        NSUInteger before = store.mods.count;
        NSArray<NSString *> *failures = [store deleteMods:selected];
        NSUInteger deleted = before - store.mods.count;
        if (failures.count) [store reloadMods];
        [self.pageContent updateValues:@{@"rows": [self modRows]}];
        if (!failures.count) return;
        NSString *result = deleted ? [NSString stringWithFormat:@"已删除 %lu 个模组，部分操作失败", (unsigned long)deleted]
                                   : @"删除失败";
        UIAlertController *failure = [UIAlertController alertControllerWithTitle:result
            message:[failures componentsJoinedByString:@"\n"] preferredStyle:UIAlertControllerStyleAlert];
        [failure addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
        [self presentViewController:failure animated:YES completion:nil];
    }]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)setModAtIndex:(NSInteger)index enabled:(BOOL)enabled {
    if (index < 0 || index >= (NSInteger)NCLRStore.shared.mods.count) return;
    NCLRMod *mod = NCLRStore.shared.mods[index];
    if (enabled && mod.stateReport) {
        NSString *home = NCLRInstanceHome();
        NSString *profile = NCLRStore.shared.javaNativeProfile;
        UIAlertController *progress = [UIAlertController alertControllerWithTitle:@"正在核对状态报告"
            message:nil preferredStyle:UIAlertControllerStyleAlert];
        [self presentViewController:progress animated:YES completion:^{
            dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
                NSString *issue = NCLRReportError(mod.path, home, profile);
                dispatch_async(dispatch_get_main_queue(), ^{
                    [progress dismissViewControllerAnimated:YES completion:^{
                        if (![home isEqual:NCLRInstanceHome()] || ![profile isEqual:NCLRStore.shared.javaNativeProfile]) return;
                        if (!issue) [NCLRStore.shared setMod:mod enabled:YES];
                        [self.pageContent updateValues:@{@"rows": [self modRows]}];
                        [self showConversionReport:issue ? @[issue] : @[]];
                    }];
                });
            });
        }];
        return;
    }
    [NCLRStore.shared setMod:mod enabled:enabled];
    [self.pageContent updateValues:@{@"rows": [self modRows]}];
}
@end

@interface NCLRPackController : NCLRPageController <UIDocumentPickerDelegate>
@property (nonatomic, copy) NSString *pageTitle;
@property (nonatomic, copy) NSString *directoryName;
@property (nonatomic, copy) NSString *emptyText;
@property (nonatomic, copy) NSArray<NSString *> *extensions;
@property (nonatomic, assign) NSInteger downloadCategory;
@end

@implementation NCLRPackController
- (NSString *)directoryPath {
    return [NCLRStore.shared resourceDirectoryNamed:self.directoryName ?: @""];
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

- (NSArray<NSString *> *)sortedPackFiles {
    NSString *directory = self.directoryPath;
    NSMutableArray<NSString *> *files = [NSMutableArray array];
    for (NSString *file in [NSFileManager.defaultManager contentsOfDirectoryAtPath:directory error:nil]) {
        BOOL folder = NO;
        NSString *path = [directory stringByAppendingPathComponent:file];
        if ([file hasPrefix:@"."]) continue;
        if ([NSFileManager.defaultManager fileExistsAtPath:path isDirectory:&folder] &&
            (folder || [self.extensions containsObject:file.pathExtension.lowercaseString])) {
            [files addObject:file];
        }
    }
    return [files sortedArrayUsingSelector:@selector(localizedCaseInsensitiveCompare:)];
}

- (NSArray *)packRows {
    NSString *directory = self.directoryPath;
    NSMutableArray *rows = [NSMutableArray array];
    [[self sortedPackFiles] enumerateObjectsUsingBlock:^(NSString *file, NSUInteger index, BOOL *stop) {
        NSString *path = [directory stringByAppendingPathComponent:file];
        BOOL isDirectory = NO;
        [[NSFileManager defaultManager] fileExistsAtPath:path isDirectory:&isDirectory];
        NSDictionary *attributes = [[NSFileManager defaultManager] attributesOfItemAtPath:path error:nil];
        NSString *detail = isDirectory
            ? [NSString stringWithFormat:@"%@/%@ · 文件夹", self.directoryName, file]
            : [NSString stringWithFormat:@"%@/%@ · %llu KB", self.directoryName, file,
                [attributes[NSFileSize] unsignedLongLongValue] / 1024];
        [rows addObject:@{@"id": file, @"title": file, @"detail": detail, @"index": @(index),
                          @"path": path, @"kind": self.directoryName, @"folder": @(isDirectory),
                          @"bytes": @(attributes.fileSize), @"revision": @(attributes.fileModificationDate.timeIntervalSince1970)}];
    }];
    return rows;
}

- (void)viewDidLoad {
    [super viewDidLoad];
    __weak typeof(self) weakSelf = self;
    [self hostPage:@"pack" values:@{
        @"title": self.pageTitle ?: @"文件",
        @"empty": self.emptyText ?: @"还没有文件。点击右上角导入。",
        @"rows": [self packRows],
    } action:^(NSString *action, NSDictionary *values) {
        if ([action isEqual:@"import"]) [weakSelf importTapped];
        else if ([action isEqual:@"download"]) [weakSelf downloadTapped];
        else if ([action isEqual:@"delete"]) {
            NSString *identifier = [values[@"id"] isKindOfClass:NSString.class] ? values[@"id"] : nil;
            [weakSelf confirmDeleteOfFile:identifier atIndex:[values[@"index"] integerValue]];
        }
    }];
}

- (void)importTapped {
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initWithDocumentTypes:@[@"public.data"] inMode:UIDocumentPickerModeImport];
    picker.delegate = self;
    picker.allowsMultipleSelection = NO;
    [self presentViewController:picker animated:YES completion:nil];
}

- (void)downloadTapped {
    if (self.onOpenDownload) self.onOpenDownload(self.downloadCategory);
}

- (void)confirmDeleteOfFile:(NSString *)identifier atIndex:(NSInteger)index {
    NSArray<NSString *> *files = [self sortedPackFiles];
    NSString *file = nil;
    if (identifier.length && [files containsObject:identifier]) file = identifier;
    else if (index >= 0 && index < (NSInteger)files.count) file = files[index];
    if (file == nil) return;
    NSString *path = [self.directoryPath stringByAppendingPathComponent:file];
    BOOL isDirectory = NO;
    [[NSFileManager defaultManager] fileExistsAtPath:path isDirectory:&isDirectory];
    NSString *impact = isDirectory
        ? @"将删除这个文件夹及其中的全部内容，且不可恢复。"
        : @"将永久删除这个本地文件，且不可恢复。";
    NSString *title = [NSString stringWithFormat:@"删除%@？", self.pageTitle ?: @"文件"];
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:title
        message:[NSString stringWithFormat:@"%@\n%@", file, impact]
        preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    __weak typeof(self) weakSelf = self;
    [alert addAction:[UIAlertAction actionWithTitle:@"删除" style:UIAlertActionStyleDestructive handler:^(UIAlertAction *action) {
        NCLRPackController *controller = weakSelf;
        if (controller == nil) return;
        NSError *problem = nil;
        if (![NSFileManager.defaultManager removeItemAtPath:path error:&problem]) {
            UIAlertController *failure = [UIAlertController alertControllerWithTitle:@"删除失败"
                message:problem.localizedDescription ?: @"无法删除文件"
                preferredStyle:UIAlertControllerStyleAlert];
            [failure addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
            [controller presentViewController:failure animated:YES completion:nil];
            return;
        }
        [controller.pageContent updateValues:@{@"rows": [controller packRows]}];
        if (controller.onDataChanged) controller.onDataChanged();
    }]];
    [self presentViewController:alert animated:YES completion:nil];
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

@interface NCLRCommunitySessionDelegate : NSObject <NSURLSessionTaskDelegate>
@end

@implementation NCLRCommunitySessionDelegate
- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task
    willPerformHTTPRedirection:(NSHTTPURLResponse *)response newRequest:(NSURLRequest *)request
              completionHandler:(void (^)(NSURLRequest *))completionHandler {
    completionHandler(nil);
}
@end

static NSString *NCLRCommunityAPI(NSString *input) {
    NSURLComponents *parts = [NSURLComponents componentsWithString:
        [input stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet]];
    if (![parts.scheme.lowercaseString isEqual:@"https"] || !parts.host.length ||
        parts.user || parts.password || parts.query || parts.fragment ||
        [parts.percentEncodedPath containsString:@"%5C"] || [parts.path containsString:@"\\"]) return nil;
    parts.scheme = @"https";
    parts.host = parts.host.lowercaseString;
    if ([parts.port isEqual:@443]) parts.port = nil;
    NSString *api = parts.URL.absoluteString;
    while ([api hasSuffix:@"/"]) api = [api substringToIndex:api.length - 1];
    return api;
}

static void NCLRCommunityRequest(NSString *api, NSString *action, NSDictionary *body,
                                  void (^completion)(NSInteger, NSDictionary *)) {
    NSURL *url = [NSURL URLWithString:[NSString stringWithFormat:@"%@/authserver/%@", api, action]];
    NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:url];
    request.HTTPMethod = @"POST";
    request.HTTPBody = [NSJSONSerialization dataWithJSONObject:body options:0 error:nil];
    [request setValue:@"application/json" forHTTPHeaderField:@"Content-Type"];
    NSURLSessionConfiguration *config = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    config.timeoutIntervalForRequest = 20;
    config.timeoutIntervalForResource = 30;
    config.URLCredentialStorage = nil;
    NSURLSession *session = [NSURLSession sessionWithConfiguration:config
        delegate:[[NCLRCommunitySessionDelegate alloc] init] delegateQueue:nil];
    [[session dataTaskWithRequest:request completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
        NSInteger status = error ? 0 : [(NSHTTPURLResponse *)response statusCode];
        id result = status == 200 && data.length ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        dispatch_async(dispatch_get_main_queue(), ^{
            completion(status, [result isKindOfClass:NSDictionary.class] ? result : nil);
        });
    }] resume];
    [session finishTasksAndInvalidate];
}

static NSString *NCLRAccountKind(NSDictionary *account) {
    if ([account[@"type"] isEqual:@"msa"]) return @"Microsoft 正版";
    if ([account[@"type"] isEqual:@"offline"]) return @"离线 · 本机";
    NSString *host = [NSURL URLWithString:account[@"api"]].host;
    return host.length ? [@"第三方 · " stringByAppendingString:host] : @"第三方";
}

static NSURL *NCLRPreviewTextureURL(id value, BOOL microsoft) {
    NSString *source = NCLRString(value);
    NSURLComponents *parts = source.length ? [NSURLComponents componentsWithString:source] : nil;
    if (!parts.host.length || parts.user || parts.password) return nil;
    if (microsoft) {
        if (![parts.host.lowercaseString isEqual:@"textures.minecraft.net"] ||
            ![parts.path hasPrefix:@"/texture/"] || parts.port) return nil;
        parts.scheme = @"https";
    }
    return [parts.scheme.lowercaseString isEqual:@"https"] ? parts.URL : nil;
}

static NSCache<NSString *, NSDictionary *> *NCLRAccountPreviewCache(void) {
    static NSCache *cache;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ cache = [NSCache new]; cache.countLimit = 24; });
    return cache;
}

typedef void (^NCLRAccountPreview)(UIImage *skin, UIImage *cape, BOOL slim);

static void NCLRDownloadPreviewPNG(NSURL *url, void (^completion)(UIImage *)) {
    if (!url) { completion(nil); return; }
    NSURLRequest *request = [NSURLRequest requestWithURL:url
        cachePolicy:NSURLRequestUseProtocolCachePolicy timeoutInterval:10];
    [[NSURLSession.sharedSession dataTaskWithRequest:request completionHandler:
        ^(NSData *data, NSURLResponse *response, NSError *error) {
        NSInteger status = [(NSHTTPURLResponse *)response statusCode];
        UIImage *image = !error && status == 200 && data.length <= 2 * 1024 * 1024 &&
            [response.URL.scheme.lowercaseString isEqual:@"https"] ? [UIImage imageWithData:data] : nil;
        dispatch_async(dispatch_get_main_queue(), ^{ completion(image); });
    }] resume];
}

static void NCLRLoadAccountPreview(NSDictionary *account, BOOL usePlaceholder, NCLRAccountPreview display) {
    if (!account) { display(nil, nil, NO); return; }
    UIImage *steve = usePlaceholder ? [UIImage imageWithContentsOfFile:NCLROfflineSkinPath(nil) ?: @""] : nil;
    if ([account[@"type"] isEqual:@"offline"]) {
        NSString *path = NCLROfflineSkinPath(account);
        UIImage *skin = [UIImage imageWithContentsOfFile:path ?: @""];
        UIImage *cape = [UIImage imageWithContentsOfFile:NCLRString(account[@"cape"]) ?: @""];
        display(skin ?: steve, cape, [NCLRString(account[@"skin"]) length] && [account[@"slim"] boolValue]);
        return;
    }
    NSString *key = account[@"key"];
    BOOL microsoft = [account[@"type"] isEqual:@"msa"];
    NSString *uuid = account[@"uuid"];
    UIImage *local = microsoft ? [UIImage imageWithContentsOfFile:NCLRTextureCache(uuid, @"skin.png") ?: @""] : nil;
    UIImage *localCape = local ? [UIImage imageWithContentsOfFile:NCLRTextureCache(uuid, @"cape.png") ?: @""] : nil;
    NSDictionary *skinInfo = local ? NCLRActiveTexture(NCLRReadAppearance(uuid), @"skins") : nil;
    if (local && skinInfo) {
        display(local, localCape, [NCLRString(skinInfo[@"variant"]).lowercaseString isEqual:@"slim"]);
        return;
    }
    NSDictionary *preview = [NCLRAccountPreviewCache() objectForKey:key];
    if (preview) {
        display(preview[@"skin"], preview[@"cape"], [preview[@"slim"] boolValue]);
        return;
    }
    display(local ?: steve, localCape, NO);
    NSString *base = microsoft ? @"https://sessionserver.mojang.com" : NCLRCommunityAPI(account[@"api"]);
    if (!base.length || !NCLRCanonicalUUID(uuid)) return;
    NSString *route = microsoft ? @"/session/minecraft/profile/" : @"/sessionserver/session/minecraft/profile/";
    NSURL *url = [NSURL URLWithString:[NSString stringWithFormat:@"%@%@%@", base, route, uuid]];
    NSURLRequest *request = [NSURLRequest requestWithURL:url
        cachePolicy:NSURLRequestUseProtocolCachePolicy timeoutInterval:10];

    // The sidebar and the wardrobe can request the same profile on the same run loop.
    static NSMutableDictionary<NSString *, NSMutableArray *> *inFlight;
    if (!inFlight) inFlight = [NSMutableDictionary new];
    if (inFlight[key]) { [inFlight[key] addObject:[display copy]]; return; }
    inFlight[key] = [NSMutableArray arrayWithObject:[display copy]];
    void (^finish)(UIImage *, UIImage *, BOOL) = ^(UIImage *skin, UIImage *cape, BOOL slim) {
        NSArray *listeners = [inFlight[key] copy];
        [inFlight removeObjectForKey:key];
        if (!skin) return;
        NSMutableDictionary *value = [@{@"skin": skin, @"slim": @(slim)} mutableCopy];
        value[@"cape"] = cape;
        [NCLRAccountPreviewCache() setObject:value forKey:key];
        for (NCLRAccountPreview listener in listeners) listener(skin, cape, slim);
    };
    [[NSURLSession.sharedSession dataTaskWithRequest:request completionHandler:
        ^(NSData *data, NSURLResponse *response, NSError *error) {
        id profile = !error && [(NSHTTPURLResponse *)response statusCode] == 200 && data.length && data.length <= 256 * 1024
            ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        id properties = [profile isKindOfClass:NSDictionary.class] ? profile[@"properties"] : nil;
        NSDictionary *textures = nil;
        if ([properties isKindOfClass:NSArray.class]) {
            for (id entry in properties) {
                if (![entry isKindOfClass:NSDictionary.class] || ![entry[@"name"] isEqual:@"textures"]) continue;
                NSString *encoded = NCLRString(entry[@"value"]);
                NSData *decoded = encoded.length ? [[NSData alloc] initWithBase64EncodedString:encoded options:0] : nil;
                id payload = decoded ? [NSJSONSerialization JSONObjectWithData:decoded options:0 error:nil] : nil;
                id map = [payload isKindOfClass:NSDictionary.class] ? payload[@"textures"] : nil;
                if ([map isKindOfClass:NSDictionary.class]) textures = map;
                break;
            }
        }
        id skin = [textures[@"SKIN"] isKindOfClass:NSDictionary.class] ? textures[@"SKIN"] : nil;
        id cape = [textures[@"CAPE"] isKindOfClass:NSDictionary.class] ? textures[@"CAPE"] : nil;
        id metadata = [skin[@"metadata"] isKindOfClass:NSDictionary.class] ? skin[@"metadata"] : nil;
        BOOL slim = [metadata[@"model"] isEqual:@"slim"];
        NSURL *skinURL = NCLRPreviewTextureURL(skin[@"url"], microsoft);
        NSURL *capeURL = NCLRPreviewTextureURL(cape[@"url"], microsoft);
        dispatch_async(dispatch_get_main_queue(), ^{
            if (!skinURL) { finish(nil, nil, NO); return; }
            dispatch_group_t downloads = dispatch_group_create();
            __block UIImage *skinImage = nil, *capeImage = nil;
            dispatch_group_enter(downloads);
            NCLRDownloadPreviewPNG(skinURL, ^(UIImage *image) { skinImage = image; dispatch_group_leave(downloads); });
            dispatch_group_enter(downloads);
            NCLRDownloadPreviewPNG(capeURL, ^(UIImage *image) { capeImage = image; dispatch_group_leave(downloads); });
            dispatch_group_notify(downloads, dispatch_get_main_queue(), ^{ finish(skinImage, capeImage, slim); });
        });
    }] resume];
}

static NCLRAccountPalette *NCLRLauncherPalette(void) {
    return [[NCLRAccountPalette alloc] initWithCanvas:NCLRCanvas() surface:NCLRSurface()
        accent:NCLRAccent() foreground:NCLRSidebarSelectedForeground() secondary:NCLRSidebarUnselectedForeground()];
}

// Crop a fixed home viewport around the grass anchor. The two layers share
// the same scale so resizing the sheet keeps the player's feet on the island.
@interface NCLRAccountScene : UIView
@property (nonatomic, strong) UIImageView *island;
@property (nonatomic, strong) NCLRPlayerStage *stage;
@end

@implementation NCLRAccountScene
- (instancetype)initWithFrame:(CGRect)frame {
    if (!(self = [super initWithFrame:frame])) return nil;
    self.clipsToBounds = YES;
    self.backgroundColor = [UIColor colorWithRed:0.55 green:0.79 blue:0.98 alpha:1];
    _island = [UIImageView new];
    _stage = [[NCLRPlayerStage alloc] initWithFrame:CGRectZero skyIsland:YES];
    [self addSubview:_island];
    [self addSubview:_stage];

    static NSCache *cache;
    static dispatch_queue_t queue;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        cache = [NSCache new];
        cache.countLimit = 1;
        queue = dispatch_queue_create("dev.nclr.account-island", DISPATCH_QUEUE_SERIAL);
    });
    NSString *jar = [NCLRDocuments() stringByAppendingPathComponent:@".nclr-cache/client.jar"];
    NSDictionary *attrs = [NSFileManager.defaultManager attributesOfItemAtPath:jar error:nil];
    NSString *key = [NSString stringWithFormat:@"%@:%@", attrs[NSFileSize], attrs[NSFileModificationDate]];
    __weak UIImageView *target = _island;
    dispatch_async(queue, ^{
        @autoreleasepool {
            UIImage *image = [cache objectForKey:key];
            if (!image) {
                CGImageRef scene = NCLRCreateSkyIsland(jar, 1600, 800, 320, 0, NO);
                if (!scene) return;
                image = [UIImage imageWithCGImage:scene];
                CGImageRelease(scene);
                [cache setObject:image forKey:key];
            }
            dispatch_async(dispatch_get_main_queue(), ^{ target.image = image; });
        }
    });
    return self;
}

- (void)layoutSubviews {
    [super layoutSubviews];
    CGFloat h = CGRectGetHeight(self.bounds), x = CGRectGetMidX(self.bounds);
    CGFloat feet = h * 0.81, sceneHeight = h * 1.72;
    // 320 px sidebar + 20% of the remaining 1280 px, in an 800 px tall image.
    _island.frame = CGRectMake(x - 0.72 * sceneHeight, feet - 0.688 * sceneHeight,
                               2 * sceneHeight, sceneHeight);
    CGFloat playerHeight = 0.48 * sceneHeight;
    _stage.frame = CGRectMake(x - 0.31 * playerHeight, feet - 0.886 * playerHeight,
                              0.62 * playerHeight, playerHeight);
}
@end

@interface NCLRAccountController : NCLRPageController <UIDocumentPickerDelegate, UIAdaptivePresentationControllerDelegate>
@property (nonatomic, copy) NSDictionary *detailAccount;
@property (nonatomic, strong) NCLRAccountWardrobeController *wardrobe;
@property (nonatomic, copy) dispatch_block_t onReturnToLauncher;
@property (nonatomic, strong) NCLRAccountSheetController *nativeAccountSheet;
@property (nonatomic, copy) void (^skinPicked)(NSData *, NSString *);
@property (nonatomic, copy) NSString *sheetPage;
@property (nonatomic, strong) NSData *draftSkin;
@property (nonatomic, strong) NSData *draftCape;
@property (nonatomic, copy) NSString *draftSkinName;
@property (nonatomic, copy) NSString *draftCapeName;
@property (nonatomic) BOOL draftSlim;
@property (nonatomic, strong) NCLRAccountScene *editorScene;
@property (nonatomic, copy) NSString *existingSkin;
@property (nonatomic, copy) NSString *existingCape;
@property (nonatomic) BOOL premiumSkinChanged;
@property (nonatomic, copy) void (^premiumContinuation)(void);
@property (nonatomic, copy) NSArray<NSDictionary *> *availableRoles;
@property (nonatomic, copy) NSString *roleToken;
@property (nonatomic, copy) NSString *roleClientToken;
@property (nonatomic, copy) NSString *roleAPI;
- (void)loginMicrosoftThen:(void (^)(void))next;
- (void)showCommunityLogin:(NSString *)api;
- (void)createOfflineAccount;
- (void)showSettingsForAccount:(NSDictionary *)profile;
@end

@implementation NCLRAccountController
- (void)viewDidLoad {
    [super viewDidLoad];
    __weak typeof(self) weakSelf = self;
    self.wardrobe = [[NCLRAccountWardrobeController alloc] initWithPalette:NCLRLauncherPalette()
        actionHandler:^(NSString *action, NSDictionary *values) {
        [weakSelf handleWardrobeAction:action values:values];
    }];
    [self addChildViewController:self.wardrobe];
    UIView *wardrobeView = self.wardrobe.view;
    wardrobeView.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:wardrobeView];
    [NSLayoutConstraint activateConstraints:@[
        [wardrobeView.leadingAnchor constraintEqualToAnchor:self.view.leadingAnchor],
        [wardrobeView.trailingAnchor constraintEqualToAnchor:self.view.trailingAnchor],
        [wardrobeView.topAnchor constraintEqualToAnchor:self.view.topAnchor],
        [wardrobeView.bottomAnchor constraintEqualToAnchor:self.view.bottomAnchor],
    ]];
    [self.wardrobe didMoveToParentViewController:self];
    [self renderAccounts];
}

- (void)handleWardrobeAction:(NSString *)action values:(NSDictionary *)values {
    if (self.nativeAccountSheet) return;
    __weak typeof(self) weakSelf = self;
    if ([action isEqual:@"returnToLauncher"]) {
        if (self.onReturnToLauncher) self.onReturnToLauncher();
    } else if ([action isEqual:@"microsoft"]) {
        [self showMicrosoftLogin];
    } else if ([action isEqual:@"community"]) {
        [self authorizeOffline:NO then:^{ [weakSelf showCommunityLogin:nil]; }];
    } else if ([action isEqual:@"offline"]) {
        [self authorizeOffline:YES then:^{ [weakSelf createOfflineAccount]; }];
    } else if ([action isEqual:@"settings"] || [action isEqual:@"use"]) {
        for (NSDictionary *profile in NCLRAuth.shared.accounts) {
            if (![profile[@"key"] isEqual:values[@"key"]]) continue;
            if ([action isEqual:@"settings"]) [self showSettingsForAccount:profile];
            else [self useAccount:profile];
            break;
        }
    }
}

- (void)renderAccounts {
    NCLRAuth *auth = NCLRAuth.shared;
    NSArray<NSDictionary *> *accounts = auth.accounts;
    NSDictionary *selected = auth.selectedAccount;
    BOOL alternatives = auth.canUseAlternativeAccounts;
    BOOL offlineAllowed = auth.canUseOfflineAccounts;
    NSMutableArray<NSDictionary *> *entries = [NSMutableArray arrayWithCapacity:accounts.count];
    for (NSDictionary *profile in accounts) {
        BOOL offline = [profile[@"type"] isEqual:@"offline"];
        BOOL microsoft = [profile[@"type"] isEqual:@"msa"];
        NSString *token = offline ? nil : NCLRReadAccountSecret(profile[@"key"]);
        BOOL active = [selected[@"key"] isEqual:profile[@"key"]];
        BOOL locked = !microsoft && !(offline ? offlineAllowed : alternatives);
        BOOL recoverable = microsoft && NCLRAuthCanRenewAccount(profile[@"key"]);
        BOOL expired = !offline && (!token.length || NCLRTokenExpired(token)) && !recoverable;
        NSString *status = locked ? @"需正版" : expired ? @"重新登录" : active ? @"使用中" : @"使用";
        [entries addObject:@{@"key": profile[@"key"], @"name": profile[@"name"], @"kind": NCLRAccountKind(profile),
            @"type": profile[@"type"], @"status": status, @"selected": @(active),
            @"inUse": @(active && !locked && !expired)}];
    }
    NCLRAccountScene *scene = [[NCLRAccountScene alloc] initWithFrame:CGRectZero];
    [scene.stage setPlayerYaw:0.52];
    [self.wardrobe showAccounts:entries scene:scene gameHome:NCLRStore.shared.instanceDirectory
                  resourceHome:NCLRStore.shared.resourceHome gameVersion:NCLRStore.shared.selected.gameVersion ?: @"26.3"];
    __weak NCLRAccountWardrobeController *wardrobe = self.wardrobe;
    __weak NCLRAccountScene *target = scene;
    for (NSDictionary *profile in accounts) {
        NSString *key = profile[@"key"];
        BOOL active = [selected[@"key"] isEqual:key];
        NCLRLoadAccountPreview(profile, YES, ^(UIImage *skin, UIImage *cape, BOOL slim) {
            NCLRAccountScene *current = target;
            if (!current) return;
            if (active) [current.stage showSkin:skin cape:cape slim:slim];
            UIImage *avatar = NCLRSkinHeadImage(skin);
            if (avatar) [wardrobe showAvatar:avatar forAccountKey:key preview:current];
        });
    }
}

- (void)clearPendingRoles {
    self.availableRoles = nil;
    self.roleToken = nil;
    self.roleClientToken = nil;
    self.roleAPI = nil;
}

- (void)clearAccountFlow {
    self.detailAccount = nil;
    self.editorScene = nil;
    self.existingSkin = nil;
    self.existingCape = nil;
    self.premiumSkinChanged = NO;
    self.skinPicked = nil;
    self.premiumContinuation = nil;
    self.sheetPage = nil;
    self.draftSkin = nil;
    self.draftCape = nil;
    self.draftSkinName = nil;
    self.draftCapeName = nil;
    self.draftSlim = NO;
    [self clearPendingRoles];
    self.nativeAccountSheet = nil;
}

- (void)closeAccountFlow {
    NCLRAccountSheetController *sheet = self.nativeAccountSheet;
    if (!sheet || sheet.isModalInPresentation || sheet.isBeingDismissed) return;
    [sheet.view endEditing:YES];
    __weak typeof(self) weakSelf = self;
    [sheet dismissViewControllerAnimated:YES completion:^{
        if (weakSelf.nativeAccountSheet == sheet) [weakSelf clearAccountFlow];
    }];
}

- (void)presentationControllerDidDismiss:(UIPresentationController *)presentationController {
    if (presentationController.presentedViewController == self.nativeAccountSheet) [self clearAccountFlow];
}

- (void)showSheet:(NSString *)page values:(NSDictionary *)values {
    NCLRAccountSheetController *sheet = self.nativeAccountSheet;
    BOOL shouldPresent = sheet == nil;
    if (shouldPresent) {
        __weak typeof(self) weakSelf = self;
        sheet = [[NCLRAccountSheetController alloc] initWithPalette:NCLRLauncherPalette()
            actionHandler:^(NSString *action, NSDictionary *payload) {
            [weakSelf handleSheetAction:action values:payload];
        }];
        sheet.modalPresentationStyle = UIModalPresentationPageSheet;
        sheet.presentationController.delegate = self;
        self.nativeAccountSheet = sheet;
    }
    if ([self.sheetPage isEqual:@"roles"] && ![page isEqual:@"roles"]) [self clearPendingRoles];
    self.sheetPage = page;
    [sheet showPage:page values:values];
    if (shouldPresent) [self presentViewController:sheet animated:YES completion:nil];
}

- (void)showAccountMessage:(NSString *)message {
    [self.nativeAccountSheet showMessage:message error:YES];
}

- (void)authorizeOffline:(BOOL)offline then:(void (^)(void))next {
    if (offline ? NCLRAuth.shared.canUseOfflineAccounts : NCLRAuth.shared.canUseAlternativeAccounts) { next(); return; }
    self.premiumContinuation = next;
    [self showSheet:@"required" values:@{@"detail": NCLRMicrosoftRequiredMessage}];
}

- (void)showMicrosoftLogin {
    [self showSheet:@"microsoft" values:@{}];
}

- (void)showCommunityLogin:(NSString *)api {
    NSString *saved = [NSUserDefaults.standardUserDefaults stringForKey:@"NCLRLastCommunityAPI"];
    [self showSheet:@"community" values:@{@"api": api ?: saved ?: @""}];
}

- (void)createOfflineAccount {
    self.editorScene = [[NCLRAccountScene alloc] initWithFrame:CGRectZero];
    [self renderEditor];
}

- (void)showSettingsForAccount:(NSDictionary *)profile {
    if (self.nativeAccountSheet) return;
    self.detailAccount = profile;
    BOOL offline = [profile[@"type"] isEqual:@"offline"];
    if (offline || [profile[@"type"] isEqual:@"msa"]) {
        self.editorScene = [[NCLRAccountScene alloc] initWithFrame:CGRectZero];
        if (offline) {
            self.existingSkin = NCLRString(profile[@"skin"]);
            self.existingCape = NCLRString(profile[@"cape"]);
            self.draftSkinName = NCLRString(NCLRSkinWithId(self.existingSkin.lastPathComponent)[@"name"]);
            self.draftSlim = self.existingSkin.length && [profile[@"slim"] boolValue];
        } else {
            __weak typeof(self) weakSelf = self;
            __weak NCLRAccountScene *scene = self.editorScene;
            NCLRLoadAccountPreview(profile, NO, ^(UIImage *skin, UIImage *cape, BOOL slim) {
                typeof(self) owner = weakSelf;
                if (!scene || owner.editorScene != scene) return;
                owner.draftCape = cape ? UIImagePNGRepresentation(cape) : nil;
                if (!owner.premiumSkinChanged) {
                    owner.draftSkin = skin ? UIImagePNGRepresentation(skin) : nil;
                    owner.draftSlim = slim;
                }
                if ([owner.sheetPage isEqual:@"settings"]) [owner renderSettings];
            });
        }
    }
    [self renderSettings];
}

- (void)renderSettings {
    if (!self.detailAccount) return;
    if (self.editorScene) { [self renderEditor]; return; }
    [self showSheet:@"settings" values:@{@"title": self.detailAccount[@"name"],
                                         @"detail": NCLRAccountKind(self.detailAccount)}];
}

- (void)renderEditor {
    NSDictionary *profile = self.detailAccount;
    BOOL premium = [profile[@"type"] isEqual:@"msa"];
    NSString *token = premium ? NCLRReadAccountSecret(profile[@"key"]) : nil;
    BOOL available = premium ? ((token.length && !NCLRTokenExpired(token)) || NCLRAuthCanRenewAccount(profile[@"key"]))
                             : NCLRAuth.shared.canUseOfflineAccounts;
    UIImage *skin = self.draftSkin ? [UIImage imageWithData:self.draftSkin] :
        (self.existingSkin.length ? [UIImage imageWithContentsOfFile:self.existingSkin] : nil);
    UIImage *cape = self.draftCape ? [UIImage imageWithData:self.draftCape] :
        (self.existingCape.length ? [UIImage imageWithContentsOfFile:self.existingCape] : nil);
    BOOL modern = skin && CGImageGetHeight(skin.CGImage) == 64 && CGImageGetWidth(skin.CGImage) == 64;
    BOOL hasSkin = self.draftSkin || self.existingSkin.length;
    BOOL hasCape = self.draftCape || self.existingCape.length;
    [self.editorScene.stage showSkin:skin cape:cape slim:modern && self.draftSlim];
    [self showSheet:profile ? @"settings" : @"offline" values:@{
        @"title": profile[@"name"] ?: @"", @"preview": self.editorScene,
        @"premium": @(premium), @"offline": @(!premium), @"canEdit": @(available),
        @"skin": self.draftSkinName ?: (hasSkin ? @"当前皮肤" : (premium ? @"账号皮肤" : @"史蒂夫")),
        @"cape": self.draftCapeName ?: (hasCape ? @"已应用" : @"无"),
        @"hasSkin": @(hasSkin), @"hasCape": @(hasCape), @"canEditModel": @(modern),
        @"slim": @(modern && self.draftSlim), @"changed": @(self.premiumSkinChanged)
    }];
}

- (void)handleSheetAction:(NSString *)action values:(NSDictionary *)values {
    __weak typeof(self) weakSelf = self;
    if (self.nativeAccountSheet.isModalInPresentation || self.nativeAccountSheet.isBeingDismissed) return;
    if ([action isEqual:@"close"]) [self closeAccountFlow];
    else if ([action isEqual:@"returned"]) {
        if ([self.sheetPage isEqual:@"roles"]) [self clearPendingRoles];
        self.premiumContinuation = nil;
        self.sheetPage = NCLRString(values[@"page"]);
        if ([self.sheetPage isEqual:@"settings"]) [self renderSettings];
    } else if ([action isEqual:@"microsoftStart"]) {
        [self loginMicrosoftThen:self.premiumContinuation];
    } else if ([action isEqual:@"applySkin"]) {
        if ([self.detailAccount[@"type"] isEqual:@"msa"] && self.premiumSkinChanged) [self applyPremiumDraft];
    } else if ([action isEqual:@"create"] || [action isEqual:@"saveOffline"]) {
        NSString *player = [NCLRString(values[@"player"]) stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
        if (!NCLRIsValidPlayerName(player)) {
            [self showAccountMessage:@"玩家名可使用 1–16 个字母、数字或下划线。"];
            return;
        }
        if (self.detailAccount && ![self.detailAccount[@"type"] isEqual:@"offline"]) return;
        [self authorizeOffline:YES then:^{
            if ([weakSelf.sheetPage isEqual:@"required"]) [weakSelf renderEditor];
            [weakSelf saveOfflineDraft:player];
        }];
    } else if ([action isEqual:@"communityStart"]) {
        NSString *api = NCLRCommunityAPI(NCLRString(values[@"api"]));
        NSString *name = [NCLRString(values[@"user"]) stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
        NSString *password = NCLRString(values[@"password"]);
        if (!api) { [self showAccountMessage:@"请填写有效的 HTTPS 认证地址。"]; return; }
        if (!name.length || !password.length) { [self showAccountMessage:@"请填写该服务的账号和密码。"]; return; }
        [self authorizeOffline:NO then:^{
            if ([weakSelf.sheetPage isEqual:@"required"]) [weakSelf showCommunityLogin:api];
            [weakSelf authenticateCommunity:api username:name password:password];
        }];
    } else if ([action isEqual:@"role"]) {
        NSUInteger index = [values[@"index"] unsignedIntegerValue];
        if (index < self.availableRoles.count) {
            [self bindCommunityPlayer:self.availableRoles[index] api:self.roleAPI
                                token:self.roleToken clientToken:self.roleClientToken];
        }
    } else if ([action isEqual:@"relogin"]) [self reloginDetail];
    else if ([action isEqual:@"removeConfirmed"]) {
        if ([NCLRAuth.shared removeAccount:self.detailAccount]) { [self closeAccountFlow]; [self renderAccounts]; }
        else [self showAccountMessage:@"无法移除此账号，请稍后重试。"];
    } else {
        [self editSheetTexture:action values:values];
    }
}

- (void)editSheetTexture:(NSString *)action values:(NSDictionary *)values {
    BOOL premium = [self.detailAccount[@"type"] isEqual:@"msa"];
    BOOL cape = [action isEqual:@"pickCape"] || [action isEqual:@"clearCape"];
    if (!self.editorScene || (premium && cape)) return;
    [self.nativeAccountSheet showMessage:nil error:NO];
    __weak typeof(self) weakSelf = self;
    if ([action isEqual:@"pickSkin"] || [action isEqual:@"pickCape"]) {
        [self pickAccountTexture:^(NSData *data, NSString *name) {
            BOOL valid = NCLRSkinPngIsValid(data);
            NSUInteger height = valid ? CGImageGetHeight([UIImage imageWithData:data].CGImage) : 0;
            if (!valid || (cape && height != 32)) {
                [weakSelf showAccountMessage:cape ? @"披风须为 64×32 的 PNG。" : @"皮肤须为 64×64 或 64×32 的 PNG。"];
                return;
            }
            if (cape) {
                weakSelf.draftCape = data;
                weakSelf.draftCapeName = name;
            } else {
                weakSelf.draftSkin = data;
                weakSelf.draftSkinName = name;
                weakSelf.premiumSkinChanged = premium;
                if (height == 32) weakSelf.draftSlim = NO;
            }
            [weakSelf renderEditor];
        }];
        return;
    }
    if (!premium && [action isEqual:@"clearSkin"]) {
        self.draftSkin = nil;
        self.existingSkin = nil;
        self.draftSkinName = nil;
        self.draftSlim = NO;
    } else if (!premium && [action isEqual:@"clearCape"]) {
        self.draftCape = nil;
        self.existingCape = nil;
        self.draftCapeName = nil;
    } else if ([action isEqual:@"model"]) {
        self.draftSlim = [values[@"slim"] boolValue];
        self.premiumSkinChanged = premium;
    } else return;
    [self renderEditor];
}

- (void)saveOfflineDraft:(NSString *)name {
    for (NSDictionary *entry in NCLROfflineProfiles()) {
        if (![entry[@"file"] isEqual:self.detailAccount[@"file"]] &&
            [entry[@"name"] caseInsensitiveCompare:name] == NSOrderedSame) {
            [self showAccountMessage:@"已有同名离线账号，请换一个昵称。"];
            return;
        }
    }
    NSMutableDictionary *profile = [self.detailAccount mutableCopy];
    if (!profile) {
        profile = [@{@"uuid": NCLROfflineUUID(name),
                     @"file": [NSString stringWithFormat:@"nclr-%@.json", NSUUID.UUID.UUIDString.lowercaseString]} mutableCopy];
    }
    NSDictionary *skin = self.draftSkin ? NCLRWriteImportedSkin(self.draftSkin, self.draftSkinName, self.draftSlim) : nil;
    NSDictionary *cape = self.draftCape ? NCLRWriteImportedSkin(self.draftCape, @"披风", NO) : nil;
    profile[@"name"] = name;
    profile[@"skin"] = NCLRSkinPath(skin) ?: self.existingSkin ?: @"";
    profile[@"cape"] = NCLRSkinPath(cape) ?: self.existingCape ?: @"";
    profile[@"slim"] = @(self.draftSlim);
    if ((self.draftSkin && !skin) || (self.draftCape && !cape) ||
        !NCLRSaveOfflineProfile(profile, profile[@"skin"], self.draftSlim)) {
        if (skin) [NSFileManager.defaultManager removeItemAtPath:NCLRSkinPath(skin) error:nil];
        if (cape) [NSFileManager.defaultManager removeItemAtPath:NCLRSkinPath(cape) error:nil];
        [self showAccountMessage:@"无法保存离线账号或材质，请重试。"];
        return;
    }
    if (skin) NCLRRegisterImportedSkin(skin, NO);
    if (!self.detailAccount) { [self activateAccount:NCLRTypedOfflineAccount(profile)]; return; }
    [[NSNotificationCenter defaultCenter] postNotificationName:NCLRAvatarUpdatedNotification object:self];
    [self renderAccounts];
    [self closeAccountFlow];
}

- (void)activateAccount:(NSDictionary *)profile {
    [NCLRAuth.shared selectAccount:profile];
    [self renderAccounts];
    [self closeAccountFlow];
}

- (void)useAccount:(NSDictionary *)profile {
    if ([profile[@"type"] isEqual:@"msa"]) {
        NSString *token = NCLRReadAccountSecret(profile[@"key"]);
        if (token.length && !NCLRTokenExpired(token)) {
            [self activateAccount:profile];
            return;
        }
        [self showLoginProgress:@"正在续期登录…"];
        [NCLRAuth.shared refreshAccount:profile completion:^(NSDictionary *renewed, NSError *error) {
            [self hideLoginProgress];
            if (error) {
                [self showAccountMessage:error.localizedDescription ?: @"登录续期失败，请重新登录。"];
                return;
            }
            [self activateAccount:renewed];
        }];
        return;
    }
    __weak typeof(self) weakSelf = self;
    [self authorizeOffline:[profile[@"type"] isEqual:@"offline"] then:^{
        NSString *token = NCLRReadAccountSecret(profile[@"key"]);
        if ([profile[@"type"] isEqual:@"yggdrasil"] && (!token.length || NCLRTokenExpired(token))) {
            [weakSelf showCommunityLogin:profile[@"api"]];
        } else {
            [weakSelf activateAccount:profile];
        }
    }];
}

- (void)reloginDetail {
    if ([self.detailAccount[@"type"] isEqual:@"msa"]) {
        [self showMicrosoftLogin];
    } else {
        NSString *api = self.detailAccount[@"api"];
        __weak typeof(self) weakSelf = self;
        [self authorizeOffline:NO then:^{ [weakSelf showCommunityLogin:api]; }];
    }
}

- (void)authenticateCommunity:(NSString *)api username:(NSString *)username password:(NSString *)password {
    [self showLoginProgress:@"正在登录第三方服务…"];
    NSString *clientToken = NSUUID.UUID.UUIDString.lowercaseString;
    NCLRCommunityRequest(api, @"authenticate", @{
        @"username": username, @"password": password, @"clientToken": clientToken,
        @"agent": @{@"name": @"Minecraft", @"version": @1},
    }, ^(NSInteger status, NSDictionary *result) {
        [self hideLoginProgress];
        NSString *token = NCLRString(result[@"accessToken"]);
        if (status != 200 || !token.length) {
            [self showAccountMessage:status == 401 || status == 403 ? @"第三方服务拒绝了登录，请检查账号和密码。"
                                                                      : @"第三方服务未能完成登录，请检查地址和网络。"];
            return;
        }
        NSDictionary *profile = [result[@"selectedProfile"] isKindOfClass:NSDictionary.class] ? result[@"selectedProfile"] : nil;
        if (profile) {
            [self saveCommunityAccount:api player:profile token:token];
            return;
        }
        NSArray *players = [result[@"availableProfiles"] isKindOfClass:NSArray.class] ? result[@"availableProfiles"] : @[];
        NSString *issuedClient = NCLRString(result[@"clientToken"]) ?: clientToken;
        NSMutableArray *roles = [NSMutableArray array];
        NSMutableArray *titles = [NSMutableArray array];
        for (id candidate in players) {
            if (![candidate isKindOfClass:NSDictionary.class]) continue;
            NSString *name = NCLRString(candidate[@"name"]);
            NSString *uuid = NCLRCanonicalUUID(candidate[@"id"]);
            if (!NCLRIsValidPlayerName(name) || !uuid) continue;
            [roles addObject:@{@"name": name, @"id": uuid}];
            [titles addObject:name];
        }
        if (!roles.count) {
            [self showAccountMessage:@"这个第三方账号还没有可用的 Minecraft 角色。"];
            return;
        }
        self.availableRoles = roles;
        self.roleAPI = api;
        self.roleToken = token;
        self.roleClientToken = issuedClient;
        [self showSheet:@"roles" values:@{@"roles": titles}];
    });
}

- (void)bindCommunityPlayer:(NSDictionary *)profile api:(NSString *)api token:(NSString *)token clientToken:(NSString *)clientToken {
    if (!NCLRAuth.shared.canUseAlternativeAccounts) {
        [self showCommunityLogin:api];
        return;
    }
    [self showLoginProgress:@"正在绑定游戏角色…"];
    NCLRCommunityRequest(api, @"refresh", @{@"accessToken": token, @"clientToken": clientToken,
        @"selectedProfile": profile}, ^(NSInteger status, NSDictionary *result) {
        [self hideLoginProgress];
        NSDictionary *selected = [result[@"selectedProfile"] isKindOfClass:NSDictionary.class] ? result[@"selectedProfile"] : nil;
        NSString *fresh = NCLRString(result[@"accessToken"]);
        if (status != 200 || !fresh.length || ![NCLRCanonicalUUID(selected[@"id"]) isEqual:profile[@"id"]]) {
            [self showAccountMessage:@"第三方服务无法绑定所选角色，请重新登录。"];
            return;
        }
        [self saveCommunityAccount:api player:selected token:fresh];
    });
}

- (void)saveCommunityAccount:(NSString *)api player:(NSDictionary *)player token:(NSString *)token {
    if (!NCLRAuth.shared.canUseAlternativeAccounts) {
        [self showCommunityLogin:api];
        return;
    }
    NSString *name = NCLRString(player[@"name"]);
    NSString *uuid = NCLRCanonicalUUID(player[@"id"]);
    if (!NCLRIsValidPlayerName(name) || !uuid) {
        [self showAccountMessage:@"第三方服务返回的角色资料无效。"];
        return;
    }
    NSString *key = NCLRAccountID(@"yggdrasil", [NSString stringWithFormat:@"%@|%@", api, uuid]);
    if (!NCLRWriteAccountSecret(key, token)) {
        [self showAccountMessage:@"无法保存第三方登录凭据。"];
        return;
    }
    NSDictionary *account = @{@"key": key, @"type": @"yggdrasil", @"name": name, @"uuid": uuid, @"api": api};
    NCLRSetOnlineAccount(key, account);
    [NSUserDefaults.standardUserDefaults setObject:api forKey:@"NCLRLastCommunityAPI"];
    [self activateAccount:account];
}

- (void)pickAccountTexture:(void (^)(NSData *, NSString *))completion {
    UIViewController *presenter = self.nativeAccountSheet;
    if (!presenter || presenter.presentedViewController) return;
    self.skinPicked = completion;
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initForOpeningContentTypes:@[UTTypePNG] asCopy:YES];
    picker.delegate = self;
    picker.allowsMultipleSelection = NO;
    [presenter presentViewController:picker animated:YES completion:nil];
}

- (void)applyPremiumDraft {
    NSData *png = self.draftSkin;
    BOOL slim = self.draftSlim;
    if (!NCLRSkinPngIsValid(png)) { [self showAccountMessage:@"请先导入皮肤。"]; return; }
    NSDictionary *skin = NCLRWriteImportedSkin(png, self.draftSkinName ?: self.detailAccount[@"name"], slim);
    if (!skin) { [self showAccountMessage:@"无法保存皮肤文件。"]; return; }
    [self showLoginProgress:@"正在同步皮肤…"];
    void (^finish)(NSString *) = ^(NSString *error) {
        [self hideLoginProgress];
        if (error.length) {
            [NSFileManager.defaultManager removeItemAtPath:NCLRSkinPath(skin) error:nil];
            [self showAccountMessage:error];
            return;
        }
        NCLRRegisterImportedSkin(skin, YES);
        NCLRCacheSkinForPremium(self.detailAccount[@"uuid"], skin);
        [NCLRAccountPreviewCache() removeObjectForKey:self.detailAccount[@"key"]];
        self.premiumSkinChanged = NO;
        [[NSNotificationCenter defaultCenter] postNotificationName:NCLRAvatarUpdatedNotification object:self];
        [self renderAccounts];
        [self renderSettings];
        [self.nativeAccountSheet showMessage:@"已同步到 Microsoft 账号。" error:NO];
    };
    [NCLRAuth.shared refreshAccount:self.detailAccount completion:^(NSDictionary *renewed, NSError *error) {
        if (error || !renewed) { finish(error.localizedDescription ?: @"请重新登录。"); return; }
        [NCLRAuth.shared uploadSkinData:png variant:(slim ? @"slim" : @"classic")
                                token:NCLRReadAccountSecret(renewed[@"key"]) completion:finish];
    }];
}

- (void)documentPickerWasCancelled:(UIDocumentPickerViewController *)controller {
    self.skinPicked = nil;
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    void (^completion)(NSData *, NSString *) = self.skinPicked;
    self.skinPicked = nil;
    NSURL *url = urls.firstObject;
    if (!completion || !url) return;
    BOOL scoped = [url startAccessingSecurityScopedResource];
    NSData *data = [NSData dataWithContentsOfURL:url];
    if (scoped) [url stopAccessingSecurityScopedResource];
    completion(data, url.lastPathComponent.stringByDeletingPathExtension);
}

- (void)showLoginProgress:(NSString *)statusText {
    [self.nativeAccountSheet.view endEditing:YES];
    [self.nativeAccountSheet showMessage:nil error:NO];
    self.nativeAccountSheet.modalInPresentation = YES;
    [self.nativeAccountSheet showProgress:0.06 status:statusText];
}

- (void)updateLoginProgress:(CGFloat)fraction status:(NSString *)status {
    [self.nativeAccountSheet showProgress:MAX(0.02, MIN(1, fraction)) status:status];
}

- (void)hideLoginProgress {
    [self.nativeAccountSheet showProgress:0 status:nil];
    self.nativeAccountSheet.modalInPresentation = NO;
}

- (void)loginMicrosoftThen:(void (^)(void))next {
    NCLRAuth *auth = NCLRAuth.shared;
    NSDictionary *previous = auth.selectedAccount;
    if (NCLRStore.shared.clientId.length == 0) NCLRStore.shared.clientId = kNCLRDefaultClientID;
    __weak typeof(self) weakSelf = self;
    [self showLoginProgress:@"正在打开 Microsoft 登录页…"];
    auth.progressHandler = ^(CGFloat fraction, NSString *status) {
        [weakSelf updateLoginProgress:fraction status:status];
    };
    [auth startWithBrowserClientId:NCLRStore.shared.clientId presenter:self.nativeAccountSheet ?: self
        completion:^(NSString *token, NSString *name, NSString *error) {
        auth.progressHandler = nil;
        [weakSelf hideLoginProgress];
        if (error.length) {
            [weakSelf showAccountMessage:error];
            return;
        }
        if (!token.length) return;
        NSDictionary *account = auth.uuid ? NCLRSavedOnlineAccounts()[NCLRAccountID(@"msa", auth.uuid)] : nil;
        if (!account) return;
        if (next) {
            weakSelf.premiumContinuation = nil;
            if (previous) [auth selectAccount:previous];
            [weakSelf renderAccounts];
            next();
        } else {
            [weakSelf activateAccount:account];
        }
    }];
}
@end

/// Whether a picked key names the system-keyboard control, in any of the
/// spellings the pickers and saved layouts use for it.
static BOOL NCLRIsKeyboardKey(NSString *picked) {
    return [picked.lowercaseString isEqualToString:@"keyboard"] ||
        [picked isEqualToString:@"键盘"] || [picked isEqualToString:@"系统键盘"];
}

@class NCLRLayoutCanvas;

@interface NCLRKeymapController : NCLRPageController <UIDocumentPickerDelegate>
@property (nonatomic, strong) UISlider *sizeSlider;
@property (nonatomic, strong) UILabel *sizeValue;
@property (nonatomic, strong) UIButton *menuToggle;
@property (nonatomic, strong) UIStackView *sizeRow;
@property (nonatomic, strong) UISegmentedControl *sizePresetControl;
@property (nonatomic, strong) UISlider *keyOpacitySlider;
@property (nonatomic, strong) NCLRJoystickZoneEditor *zoneEditor;
@property (nonatomic, strong) CAShapeLayer *zonePreview;
@property (nonatomic, copy) NSDictionary *zoneUndo;
@property (nonatomic, strong) UILabel *keyOpacityValue;
@property (nonatomic, strong) UISegmentedControl *modeControl;
@property (nonatomic, strong) UISwitch *dynamicSwitch;
@property (nonatomic, strong) UISegmentedControl *presetControl;
@property (nonatomic, strong) UIButton *menuLeftCanvasButton;
@property (nonatomic, strong) UIButton *menuRightCanvasButton;
@property (nonatomic, strong) UISlider *menuPairSizeSlider;
@property (nonatomic, strong) UILabel *menuPairSizeValue;
@property (nonatomic, strong) UITextField *keyLabelField;
@property (nonatomic, strong) UIButton *keyArtButton;
/// The key the image picker is choosing for (nil when the picker is not for art).
@property (nonatomic, copy) NSString *pickingArtForKey;
@property (nonatomic, strong) NSArray<UIButton *> *styleButtons;
@property (nonatomic, strong) UIView *keySample;
@property (nonatomic, strong) UIStackView *sceneBar;
@property (nonatomic, strong) NSLayoutConstraint *canvasAspect;
@property (nonatomic, strong) UISwitch *leftHandedSwitch;
@property (nonatomic, strong) UISwitch *joystickSprintSwitch;
@property (nonatomic, strong) UISlider *sensitivitySlider;
@property (nonatomic, strong) UILabel *sensitivityValue;
@property (nonatomic, strong) UISlider *deadzoneSlider;
@property (nonatomic, strong) UILabel *deadzoneValue;
@property (nonatomic, strong) UISwitch *sprintButtonSwitch;
@property (nonatomic, strong) UISwitch *iconLabelsSwitch;
@property (nonatomic, strong) NCLRLayoutCanvas *preview;
@property (nonatomic, strong) UIView *selection;
@property (nonatomic, strong) UIView *resizeHandle;
@property (nonatomic, strong) NSMutableDictionary<NSString *, UIButton *> *previewButtons;
@property (nonatomic, copy) NSString *selectedKey;
@property (nonatomic, assign) CGPoint dragStartCenter;
@property (nonatomic, strong) NSLayoutConstraint *previewHeight;
@property (nonatomic, strong) NSLayoutConstraint *previewTop;
@property (nonatomic, strong) UIView *previewCard;
@property (nonatomic, strong) UIButton *canvasClose;
@property (nonatomic, strong) UIButton *undoTool;
@property (nonatomic, strong) UIButton *redoTool;
@property (nonatomic, strong) UIView *touchSettings;
@property (nonatomic, strong) UIStackView *editorWorkspace;
@property (nonatomic, strong) UIView *editorInspector;
@property (nonatomic, strong) NSLayoutConstraint *inspectorWidth;
@property (nonatomic, strong) NSLayoutConstraint *stackedInspectorHeight;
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

static const CGFloat NCLRLauncherSidebarWidth = 228.0;

// The launcher and the game read the same controller profile from Documents.
@interface NCLRSettingsController : NCLRPageController
@property (nonatomic, strong) UISlider *gyroSlider;
@property (nonatomic, strong) UISwitch *gyroInvertXSwitch;
@property (nonatomic, strong) UISwitch *gyroInvertYSwitch;
@property (nonatomic, strong) UISlider *mouseLookSensitivitySlider;
@property (nonatomic, copy) NSString *lastMouseDiagnostics;
@property (nonatomic, strong) NSTimer *mouseDiagnosticTimer;
@end

@implementation NCLRSettingsController
- (void)didMoveToParentViewController:(UIViewController *)parent {
    [super didMoveToParentViewController:parent];
    if (!parent) return;
    [self updateMouseDiagnostics];
    [self.mouseDiagnosticTimer invalidate];
    __weak typeof(self) weakSelf = self;
    self.mouseDiagnosticTimer = [NSTimer timerWithTimeInterval:0.5 repeats:YES block:^(NSTimer *timer) {
        if (!weakSelf) {
            [timer invalidate];
            return;
        }
        [weakSelf updateMouseDiagnostics];
    }];
    [NSRunLoop.mainRunLoop addTimer:self.mouseDiagnosticTimer forMode:NSRunLoopCommonModes];
}

- (void)willMoveToParentViewController:(UIViewController *)parent {
    [super willMoveToParentViewController:parent];
    if (!parent) {
        [self.mouseDiagnosticTimer invalidate];
        self.mouseDiagnosticTimer = nil;
    }
}

- (void)updateMouseDiagnostics {
    NCLRHardwareInput *input = NCLRHardwareInput.shared;
    [input refreshMouseDevice];
    NSString *diagnostics = input.mouseDiagnostics ?: @"";
    if (![self.lastMouseDiagnostics isEqual:diagnostics]) {
        self.lastMouseDiagnostics = diagnostics;
        [self.pageContent updateValues:@{@"diagnostics": diagnostics}];
    }
}

- (UISegmentedControl *)segments:(NSArray<NSString *> *)titles index:(NSInteger)index action:(SEL)action {
    UISegmentedControl *control = [[UISegmentedControl alloc] initWithItems:titles];
    control.selectedSegmentIndex = index;
    [control addTarget:self action:action forControlEvents:UIControlEventValueChanged];
    return control;
}

- (UISlider *)sliderWithMinimum:(float)minimum maximum:(float)maximum value:(float)value
                          label:(NSString *)label action:(SEL)action {
    UISlider *slider = [[UISlider alloc] init];
    slider.minimumValue = minimum;
    slider.maximumValue = maximum;
    slider.value = value;
    slider.minimumTrackTintColor = NCLRAccent();
    slider.accessibilityLabel = label;
    [slider addTarget:self action:action forControlEvents:UIControlEventValueChanged];
    return slider;
}

- (void)viewDidLoad {
    [super viewDidLoad];
    NCLRInputPreferences *preferences = NCLRInputPreferences.shared;
    UISegmentedControl *theme = [self segments:@[@"跟随系统", @"深色", @"浅色"] index:NCLRThemeModeValue
                                         action:@selector(themeChanged:)];
    BOOL mirror = NCLRResourceMirrorEnabled();
    UISegmentedControl *source = [self segments:@[@"官方源", @"国内源"] index:mirror ? 1 : 0
                                          action:@selector(downloadSourceChanged:)];
    source.accessibilityLabel = @"资源下载源";
    source.accessibilityIdentifier = @"nclr.settings.downloadSource";
    NSInteger concurrency = NCLRResourceDownloadConcurrency();
    UISlider *downloadConcurrency = [self sliderWithMinimum:1 maximum:64 value:concurrency
        label:@"资源下载并发数" action:@selector(downloadConcurrencyChanged:)];
    downloadConcurrency.accessibilityValue = [NSString stringWithFormat:@"%ld", (long)concurrency];
    NSInteger memory = NCLRWasmMemoryMib();
    UISlider *wasm = [self sliderWithMinimum:kNCLRWasmMemoryMinimumMib maximum:kNCLRWasmMemoryMaximumMib
        value:memory label:@"WASM 模组内存上限" action:@selector(wasmMemoryChanged:)];
    wasm.accessibilityValue = [NSString stringWithFormat:@"%ld MB", (long)memory];
    NSInteger stackMiB = NCLRGuestStackMiB();
    UISegmentedControl *guestStack = [self segments:@[@"低内存", @"均衡", @"高兼容"]
        index:(stackMiB == 32 ? 0 : stackMiB == 128 ? 2 : 1) action:@selector(guestStackChanged:)];
    guestStack.accessibilityLabel = @"WASM 模组执行栈";
    guestStack.accessibilityIdentifier = @"nclr.settings.guestStack";
    NSInteger budget = NCLRReadCallBudget();
    NSUInteger budgetIndex = [NCLRCallBudgetPresets() indexOfObject:@(budget)];
    UISegmentedControl *callBudget = [self segments:@[@"自动", @"0.5 秒", @"2 秒", @"8 秒", @"15 秒"]
        index:(budgetIndex == NSNotFound ? UISegmentedControlNoSegment : (NSInteger)budgetIndex)
        action:@selector(callBudgetChanged:)];
    callBudget.accessibilityLabel = @"WASM 模组单次调用时限";
    callBudget.accessibilityIdentifier = @"nclr.settings.callBudget";

    UISwitch *launchIntro = [[UISwitch alloc] init];
    launchIntro.on = NCLRLaunchIntroEnabled();
    launchIntro.onTintColor = NCLRAccent();
    launchIntro.accessibilityLabel = @"启动器开场动画";
    launchIntro.accessibilityIdentifier = @"nclr.settings.launchIntro";
    [launchIntro addTarget:self action:@selector(launchIntroChanged:) forControlEvents:UIControlEventValueChanged];

    UISwitch *motion = [[UISwitch alloc] init];
    motion.on = NCLRPageTransitionBlurEnabled();
    motion.onTintColor = NCLRAccent();
    motion.accessibilityLabel = @"页面切换模糊效果";
    [motion addTarget:self action:@selector(pageBlurChanged:) forControlEvents:UIControlEventValueChanged];

    UISwitch *gameSettings = [[UISwitch alloc] init];
    gameSettings.on = NCLRStore.shared.selected.useSharedGameSettings;
    gameSettings.onTintColor = NCLRAccent();
    gameSettings.accessibilityLabel = @"使用共享游戏设置";
    gameSettings.accessibilityIdentifier = @"nclr.settings.sharedGameSettings";
    [gameSettings addTarget:self action:@selector(sharedGameSettingsChanged:) forControlEvents:UIControlEventValueChanged];

    UISwitch *moreVersions = [[UISwitch alloc] init];
    moreVersions.on = NCLRMoreServerVersionsEnabled();
    moreVersions.onTintColor = NCLRAccent();
    moreVersions.accessibilityLabel = @"更多版本联机";
    moreVersions.accessibilityIdentifier = @"nclr.settings.moreServerVersions";
    [moreVersions addTarget:self action:@selector(moreServerVersionsChanged:) forControlEvents:UIControlEventValueChanged];

    BOOL gyroAvailable = [CMMotionManager new].gyroAvailable;
    UISwitch *gyroEnabled = [[UISwitch alloc] init];
    gyroEnabled.onTintColor = NCLRAccent();
    gyroEnabled.on = preferences.gyroEnabled;
    gyroEnabled.enabled = gyroAvailable;
    gyroEnabled.accessibilityLabel = @"启用陀螺仪视角";
    [gyroEnabled addTarget:self action:@selector(gyroToggled:) forControlEvents:UIControlEventValueChanged];
    BOOL gyroControlsEnabled = gyroAvailable && gyroEnabled.on;
    self.gyroSlider = [self sliderWithMinimum:.25 maximum:2.5 value:preferences.gyroSensitivity
        label:@"陀螺仪灵敏度" action:@selector(gyroSensitivityChanged:)];
    self.gyroSlider.enabled = gyroControlsEnabled;
    self.gyroInvertXSwitch = [self gyroAxisSwitch:preferences.gyroInvertX label:@"反转 X 轴（左右）" enabled:gyroControlsEnabled];
    self.gyroInvertYSwitch = [self gyroAxisSwitch:preferences.gyroInvertY label:@"反转 Y 轴（上下）" enabled:gyroControlsEnabled];

    self.mouseLookSensitivitySlider = [self sliderWithMinimum:0.5 maximum:10 value:preferences.mouseLookSensitivity
        label:@"外接鼠标视角灵敏度倍率" action:@selector(mouseLookSensitivityChanged:)];

    NSString *bundleVersion = [NSBundle mainBundle].infoDictionary[@"NCLRVersionName"] ?: @"V2.5.6";
    __weak typeof(self) weakSelf = self;
    [self hostPage:@"settings" values:@{
        @"theme": theme, @"source": source, @"downloadConcurrency": downloadConcurrency, @"wasm": wasm, @"motion": motion,
        @"launchIntro": launchIntro, @"moreServerVersions": moreVersions,
        @"sharedGameSettings": gameSettings, @"instanceName": NCLRStore.shared.selected.name,
        @"gyroEnabled": gyroEnabled, @"gyro": self.gyroSlider,
        @"gyroAxes": @[self.gyroInvertXSwitch, self.gyroInvertYSwitch], @"gyroAvailable": @(gyroAvailable),
        @"mouseLookSensitivity": self.mouseLookSensitivitySlider,
        @"mouseLookSensitivityValue": [NSString stringWithFormat:@"%.2f×", self.mouseLookSensitivitySlider.value],
        @"concurrencyValue": [NSString stringWithFormat:@"%ld 路", (long)concurrency],
        @"wasmValue": wasm.accessibilityValue,
        @"guestStack": guestStack,
        @"callBudget": callBudget, @"callBudgetValue": NCLRCallBudgetLabel(budget),
        @"guestStackValue": [NSString stringWithFormat:@"%ld MiB", (long)stackMiB],
        @"gyroValue": [NSString stringWithFormat:@"%.2f×", self.gyroSlider.value],
        @"diagnostics": self.lastMouseDiagnostics ?: @"",
        @"about": [NSString stringWithFormat:@"NCLR Launcher · %@\n作者 ZRXMAXLNX、可心\nMinecraft 是 Mojang / Microsoft 的产品；本项目不是官方产品。", bundleVersion],
    } action:^(NSString *action, NSDictionary *unused) {
        if ([action isEqual:@"editBackground"]) [weakSelf editLauncherBackground];
        else if ([action isEqual:@"clear"]) [weakSelf clearData];
    }];
}

- (void)editLauncherBackground {
    // Match the root controller's content column so placement and cropping are 1:1.
    UIViewController *editor = [UIViewController new];
    editor.modalPresentationStyle = UIModalPresentationFullScreen;
    NCLRHomeController *preview = [NCLRHomeController new];
    preview.appearancePreview = YES;
    [editor addChildViewController:preview];
    UIView *canvas = preview.view;
    canvas.translatesAutoresizingMaskIntoConstraints = NO;
    [editor.view addSubview:canvas];
    UIViewController *panel = [preview.pageContent makeHomeEditor];
    [editor addChildViewController:panel];
    UIView *controls = panel.view;
    controls.translatesAutoresizingMaskIntoConstraints = NO;
    [editor.view addSubview:controls];
    [NSLayoutConstraint activateConstraints:@[
        [controls.leadingAnchor constraintEqualToAnchor:editor.view.leadingAnchor],
        [controls.widthAnchor constraintEqualToConstant:NCLRLauncherSidebarWidth],
        [controls.topAnchor constraintEqualToAnchor:editor.view.topAnchor],
        [controls.bottomAnchor constraintEqualToAnchor:editor.view.bottomAnchor],
        [canvas.leadingAnchor constraintEqualToAnchor:controls.trailingAnchor],
        [canvas.trailingAnchor constraintEqualToAnchor:editor.view.trailingAnchor],
        [canvas.topAnchor constraintEqualToAnchor:editor.view.safeAreaLayoutGuide.topAnchor],
        [canvas.bottomAnchor constraintEqualToAnchor:editor.view.bottomAnchor],
    ]];
    [preview didMoveToParentViewController:editor];
    [panel didMoveToParentViewController:editor];
    [self presentViewController:editor animated:YES completion:nil];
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

- (void)gyroAxesChanged {
    NCLRInputPreferences *input = NCLRInputPreferences.shared;
    input.gyroInvertX = self.gyroInvertXSwitch.on;
    input.gyroInvertY = self.gyroInvertYSwitch.on;
    [input save];
}

- (void)gyroToggled:(UISwitch *)sender {
    NCLRInputPreferences.shared.gyroEnabled = sender.on;
    self.gyroSlider.enabled = sender.on;
    self.gyroInvertXSwitch.enabled = sender.on;
    self.gyroInvertYSwitch.enabled = sender.on;
    [NCLRInputPreferences.shared save];
}

- (void)gyroSensitivityChanged:(UISlider *)sender {
    [self.pageContent updateValues:@{@"gyroValue": [NSString stringWithFormat:@"%.2f×", sender.value]}];
    NCLRInputPreferences.shared.gyroSensitivity = sender.value;
    [NCLRInputPreferences.shared save];
}

- (void)mouseLookSensitivityChanged:(UISlider *)sender {
    NCLRInputPreferences.shared.mouseLookSensitivity = sender.value;
    [NCLRInputPreferences.shared save];
    [self.pageContent updateValues:@{@"mouseLookSensitivityValue": [NSString stringWithFormat:@"%.2f×", sender.value]}];
    horizon_ios_set_mouse_look_sensitivity(sender.value);
}

- (void)sharedGameSettingsChanged:(UISwitch *)sender {
    NCLRStore *store = NCLRStore.shared;
    store.selected.useSharedGameSettings = sender.isOn;
    [store save];
}

- (void)moreServerVersionsChanged:(UISwitch *)sender {
    [NSUserDefaults.standardUserDefaults setBool:sender.isOn forKey:kNCLRMoreServerVersionsKey];
}

- (void)launchIntroChanged:(UISwitch *)sender {
    [NSUserDefaults.standardUserDefaults setBool:sender.isOn forKey:kNCLRLaunchIntroKey];
}

- (void)pageBlurChanged:(UISwitch *)sender {
    [[NSUserDefaults standardUserDefaults] setBool:sender.isOn
                                               forKey:kNCLRPageTransitionBlurKey];
    [[NSNotificationCenter defaultCenter]
        postNotificationName:NCLRPageTransitionBlurPreferenceChangedNotification
                      object:nil];
}

- (void)downloadSourceChanged:(UISegmentedControl *)sender {
    [NSUserDefaults.standardUserDefaults setBool:sender.selectedSegmentIndex == 1
                                         forKey:kNCLRResourceMirrorKey];
}

- (void)downloadConcurrencyChanged:(UISlider *)sender {
    NSInteger value = (NSInteger)lroundf(sender.value);
    sender.value = (float)value;
    [[NSUserDefaults standardUserDefaults] setInteger:value forKey:kNCLRResourceConcurrencyKey];
    sender.accessibilityValue = [NSString stringWithFormat:@"%ld", (long)value];
    [self.pageContent updateValues:@{@"concurrencyValue": [NSString stringWithFormat:@"%ld 路", (long)value]}];
}

- (void)callBudgetChanged:(UISegmentedControl *)sender {
    NSArray<NSNumber *> *presets = NCLRCallBudgetPresets();
    NSInteger index = sender.selectedSegmentIndex;
    if (index < 0 || (NSUInteger)index >= presets.count) return;
    NSInteger ms = presets[index].integerValue;
    if (!NCLRSaveCallBudget(ms)) {
        NSUInteger previous = [presets indexOfObject:@(NCLRReadCallBudget())];
        sender.selectedSegmentIndex = previous == NSNotFound ? UISegmentedControlNoSegment : (NSInteger)previous;
        [self.pageContent updateValues:@{@"callBudgetValue": @"保存失败"}];
        return;
    }
    [self.pageContent updateValues:@{@"callBudgetValue": NCLRCallBudgetLabel(ms)}];
}

- (void)guestStackChanged:(UISegmentedControl *)sender {
    NSInteger index = sender.selectedSegmentIndex;
    if (index < 0 || index > 2) return;
    NSInteger mib = 32 << index;
    [NSUserDefaults.standardUserDefaults setInteger:mib forKey:kNCLRGuestStackKey];
    [NCLRStore.shared prepareEnabledWasm];
    [self.pageContent updateValues:@{@"guestStackValue": [NSString stringWithFormat:@"%ld MiB", (long)mib]}];
}

- (void)wasmMemoryChanged:(UISlider *)sender {
    NSInteger value = (NSInteger)lroundf(sender.value / (float)kNCLRWasmMemoryStepMib) * kNCLRWasmMemoryStepMib;
    value = MAX(kNCLRWasmMemoryMinimumMib, MIN(kNCLRWasmMemoryMaximumMib, value));
    sender.value = (float)value;
    [[NSUserDefaults standardUserDefaults] setInteger:value forKey:kNCLRWasmMemoryMibKey];
    NCLRWriteWasmMemoryCap(value);
    sender.accessibilityValue = [NSString stringWithFormat:@"%ld MB", (long)value];
    [self.pageContent updateValues:@{@"wasmValue": [NSString stringWithFormat:@"%ld MB", (long)value]}];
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

- (void)showClearError:(NSString *)message {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"无法清除本地数据"
        message:message preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleCancel handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)clearData {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"清除本地数据"
                                                                   message:@"会删除启动器配置和全部实例，包括实例内的存档、模组、原始 JAR、独立资源和按键配置。此操作不可恢复。"
                                                            preferredStyle:UIAlertControllerStyleActionSheet];
    [alert addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    [alert addAction:[UIAlertAction actionWithTitle:@"清除" style:UIAlertActionStyleDestructive
        handler:^(UIAlertAction *action) {
            NCLRStore *store = NCLRStore.shared;
            for (NCLRVersion *version in store.versions) {
                NSString *home = [store.versionsDirectory stringByAppendingPathComponent:version.identifier];
                if (NCLRRunningInstanceID || [NCLRDownloadCenterController hasPendingInstallForHome:home] ||
                    [NCLRSemanticReview isBusyForHome:home] || ![store ownsInstanceDirectory:version]) {
                    [self showClearError:@"请先结束游戏、下载和转换任务，并确认实例目录完整。"];
                    return;
                }
            }
            if (![store captureSharedSettings]) {
                [self showClearError:@"请先完成上次游戏设置的保存。"];
                return;
            }
            for (NCLRVersion *version in store.versions.copy) {
                NSString *home = [store.versionsDirectory stringByAppendingPathComponent:version.identifier];
                if (![NSFileManager.defaultManager removeItemAtPath:home error:nil]) {
                    [store save];
                    [self showClearError:@"部分实例无法移除，请检查目录权限。"];
                    return;
                }
                [store.versions removeObject:version];
            }
            [NCLRLauncherPageContent resetHomeAppearance];
            [NSFileManager.defaultManager removeItemAtPath:store.configPath error:nil];
            [NCLRStore.shared.mods removeAllObjects];
            NCLRStore.shared.selectedVersion = @"";
            [NCLRStore.shared installBuiltInVersions];
            [NCLRStore.shared save];
            if (self.onDataChanged) self.onDataChanged();
        }]];
    alert.popoverPresentationController.sourceView = self.view;
    alert.popoverPresentationController.sourceRect = CGRectMake(CGRectGetMidX(self.view.bounds),
                                                                 CGRectGetMidY(self.view.bounds), 1, 1);
    [self presentViewController:alert animated:YES completion:nil];
}
@end

@interface NCLRLayoutCanvas : UIView
@property (nonatomic, assign) NSInteger backdrop;
- (BOOL)controlsIntersectRect:(CGRect)rect;
- (void)presentFrom:(UIViewController *)editor;
- (UIStackView *)sceneBar:(UISegmentedControl *)scenes;
@end

@interface NCLRLayoutPreviewController : UIViewController
@property (nonatomic, strong) NCLRLayoutCanvas *canvas;
@property (nonatomic, strong) UIButton *closeButton;
@end

@implementation NCLRLayoutPreviewController
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.blackColor;
    [self.view addSubview:self.canvas];
    UIButton *close = [UIButton buttonWithType:UIButtonTypeSystem];
    close.backgroundColor = [UIColor colorWithWhite:0.04 alpha:0.73];
    close.tintColor = UIColor.whiteColor;
    close.layer.cornerRadius = 22;
    close.accessibilityLabel = @"退出游戏预览";
    [close setImage:[UIImage systemImageNamed:@"xmark"] forState:UIControlStateNormal];
    self.closeButton = close;
    [close addTarget:self action:@selector(close) forControlEvents:UIControlEventTouchUpInside];
    [self.view addSubview:close];
}
- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    CGFloat aspect = NCLRGameViewportAspect(self.view);
    CGFloat height = MIN(self.view.bounds.size.height, self.view.bounds.size.width / aspect);
    self.canvas.bounds = CGRectMake(0, 0, height * aspect, height);
    self.canvas.center = CGPointMake(CGRectGetMidX(self.view.bounds), CGRectGetMidY(self.view.bounds));
    [self.canvas layoutIfNeeded];
    // Keep the exit button clear of keys near the top of the preview.
    CGRect safe = CGRectInset(self.view.safeAreaLayoutGuide.layoutFrame, 6, 5);
    CGRect close = CGRectMake(CGRectGetMidX(safe) - 22, CGRectGetMinY(safe), 44, 44);
    for (NSNumber *anchor in @[@0.5, @1, @0, @0.25, @0.75]) {
        CGRect candidate = close;
        candidate.origin.x = CGRectGetMinX(safe) + anchor.doubleValue * MAX(0, safe.size.width - 44);
        CGRect target = [self.canvas convertRect:CGRectInset(candidate, -4, -4) fromView:self.view];
        if (![self.canvas controlsIntersectRect:target]) {
            close = candidate;
            break;
        }
    }
    self.closeButton.frame = close;
}
- (void)close { [self dismissViewControllerAnimated:YES completion:nil]; }
- (BOOL)prefersStatusBarHidden { return YES; }
- (BOOL)prefersHomeIndicatorAutoHidden { return YES; }
@end

@implementation NCLRLayoutCanvas
- (BOOL)controlsIntersectRect:(CGRect)rect {
    for (UIView *control in self.subviews) {
        if (!control.hidden && CGRectIntersectsRect(rect, control.frame)) return YES;
    }
    return NO;
}
- (void)presentFrom:(UIViewController *)editor {
    [editor.view endEditing:YES];
    NCLRLayoutPreviewController *preview = [NCLRLayoutPreviewController new];
    preview.canvas = self;
    preview.modalPresentationStyle = UIModalPresentationFullScreen;
    self.layer.cornerRadius = 0;
    [editor presentViewController:preview animated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
}
- (void)setBackdrop:(NSInteger)backdrop {
    _backdrop = backdrop;
    [self setNeedsDisplay];
}
- (UIStackView *)sceneBar:(UISegmentedControl *)scenes {
    NSArray *icons = @[@"square.grid.3x3", @"sun.max", @"moon"];
    NSArray *names = @[@"网格", @"白天", @"黄昏"];
    UIStackView *bar = [[UIStackView alloc] initWithArrangedSubviews:@[scenes, [UIView new]]];
    bar.alignment = UIStackViewAlignmentCenter;
    bar.spacing = 2;
    scenes.apportionsSegmentWidthsByContent = YES;
    [scenes setContentCompressionResistancePriority:UILayoutPriorityDefaultLow forAxis:UILayoutConstraintAxisHorizontal];
    for (NSInteger index = 0; index < 3; index++) {
        UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
        button.tag = index;
        button.accessibilityLabel = names[index];
        button.layer.cornerRadius = 10;
        [button setImage:[UIImage systemImageNamed:icons[index]] forState:UIControlStateNormal];
        [button addTarget:self action:@selector(changeBackdrop:) forControlEvents:UIControlEventTouchUpInside];
        [button.widthAnchor constraintEqualToConstant:36].active = YES;
        [button.heightAnchor constraintEqualToConstant:36].active = YES;
        [bar addArrangedSubview:button];
        if (index == 0) [self changeBackdrop:button];
        else button.tintColor = UIColor.secondaryLabelColor;
    }
    return bar;
}
- (void)changeBackdrop:(UIButton *)sender {
    self.backdrop = sender.tag;
    for (UIView *item in sender.superview.subviews) {
        if (![item isKindOfClass:UIButton.class]) continue;
        BOOL active = item == sender;
        item.backgroundColor = active ? [NCLRLayoutAccent() colorWithAlphaComponent:0.16] : UIColor.clearColor;
        item.tintColor = active ? [UIColor colorWithDynamicProvider:^UIColor *(UITraitCollection *traits) {
            return traits.userInterfaceStyle == UIUserInterfaceStyleDark ? NCLRLayoutAccent() : UIColor.systemTealColor;
        }] : UIColor.secondaryLabelColor;
        item.accessibilityTraits = UIAccessibilityTraitButton | (active ? UIAccessibilityTraitSelected : 0);
    }
}
- (void)drawRect:(CGRect)dirty {
    CGRect area = self.bounds;
    [[UIColor colorWithRed:0.034 green:0.064 blue:0.088 alpha:1] setFill];
    UIRectFill(area);
    if (self.backdrop) {
        UIImage *scene = [UIImage imageNamed:self.backdrop == 1 ? @"layout-village.jpg" : @"layout-survival.jpg"];
        if (scene.size.width > 0 && scene.size.height > 0) {
            CGFloat factor = MAX(area.size.width / scene.size.width, area.size.height / scene.size.height);
            CGSize size = CGSizeMake(scene.size.width * factor, scene.size.height * factor);
            CGFloat top = (area.size.height - size.height) * (self.backdrop == 1 ? 0.5 : 1);
            [scene drawInRect:CGRectMake((area.size.width - size.width) / 2, top, size.width, size.height)];
        } else {
            [[UIColor colorWithRed:0.26 green:0.49 blue:0.64 alpha:self.backdrop == 1 ? 1 : 0.35] setFill];
            UIRectFillUsingBlendMode(area, kCGBlendModeNormal);
        }
        [[UIColor colorWithWhite:0 alpha:0.15] setFill];
        UIRectFillUsingBlendMode(area, kCGBlendModeNormal);
        return;
    }
    CGContextRef context = UIGraphicsGetCurrentContext();
    CGContextSetLineWidth(context, 0.5);
    for (NSInteger index = 1; index < 20; index++) {
        CGFloat horizontal = area.size.width * index / 20.0;
        CGFloat vertical = area.size.height * index / 10.0;
        CGContextSetRGBStrokeColor(context, 0.35, 0.49, 0.58, index == 10 ? 0.50 : 0.22);
        CGContextMoveToPoint(context, horizontal, 0);
        CGContextAddLineToPoint(context, horizontal, area.size.height);
        if (index < 10) {
            CGContextMoveToPoint(context, 0, vertical);
            CGContextAddLineToPoint(context, area.size.width, vertical);
        }
        CGContextStrokePath(context);
    }
}
@end

@interface NCLRKeyCanvas : NCLRLayoutCanvas
@property (nonatomic, copy) void (^layoutKeys)(void);
@property (nonatomic, weak) UIButton *selectedButton;
@property (nonatomic, weak) UIView *resizeHandle;
@end

@implementation NCLRKeyCanvas
- (void)layoutSubviews {
    [super layoutSubviews];
    if (self.layoutKeys) self.layoutKeys();
}

- (UIView *)hitTest:(CGPoint)point withEvent:(UIEvent *)event {
    UIView *hit = [super hitTest:point withEvent:event];
    // A small key's resize handle can cover its entire centre on a scaled-down canvas.
    if (hit && hit == self.resizeHandle && self.selectedButton && !self.selectedButton.hidden) {
        CGPoint center = self.selectedButton.center;
        if (hypot(point.x - center.x, point.y - center.y) < 5) return self.selectedButton;
    }
    if (hit != self) return hit;
    UIView *nearest = nil;
    CGFloat distance = CGFLOAT_MAX;
    for (UIView *subview in self.subviews.reverseObjectEnumerator) {
        if (![subview isKindOfClass:UIButton.class] || subview.hidden || subview.alpha <= 0.0) continue;
        CGRect frame = subview.frame;
        CGFloat expandX = MAX(0.0, (44.0 - CGRectGetWidth(frame)) / 2.0);
        CGFloat expandY = MAX(0.0, (44.0 - CGRectGetHeight(frame)) / 2.0);
        CGRect target = CGRectInset(frame, -expandX, -expandY);
        if (!CGRectContainsPoint(target, point)) continue;
        CGFloat current = hypot(CGRectGetMidX(frame) - point.x, CGRectGetMidY(frame) - point.y);
        if (current < distance) {
            distance = current;
            nearest = subview;
        }
    }
    return nearest ?: hit;
}
@end

static NSString *NCLRKeypadCaption(NSString *key) {
    NCLRKeymap *map = NCLRKeymap.shared;
    if (map.labels[key].length) return map.labels[key];
    if ([key isEqual:@"move"]) return @"";
    if (map.iconLabels) {
        NSString *icon = @{@"pause":@"II", @"inventory":@"E", @"debug":@"F3", @"perspective":@"F5",
            @"sprint":@">>", @"jump":@"^", @"sneak":@"v", @"attack":@"X", @"use":@"+",
            @"chat":@"T", @"settings":@"*", @"offhand":@"F", @"shield":@"O", @"keyboard":@"K"}[key];
        if (icon) return icon;
    }
    NSString *name = @{@"pause":@"ESC", @"inventory":@"E", @"debug":@"F3", @"perspective":@"F5",
        @"sprint":@"CTRL", @"jump":@"SPACE", @"sneak":@"SHIFT", @"attack":@"LMB", @"use":@"RMB",
        @"chat":@"T", @"settings":@"F1", @"offhand":@"F", @"shield":@"RMB", @"keyboard":@"键盘"}[key];
    if (name) return name;
    if (map.combinations[key].count) return [map.combinations[key] componentsJoinedByString:@"+"];
    return [map labelForCanvasKey:key];
}

static NSString *NCLRKeypadTitle(NSString *key) {
    if (!key.length) return @"选择画布上的按键";
    return @{@"move":@"移动", @"pause":@"暂停", @"inventory":@"背包", @"debug":@"调试",
             @"perspective":@"切换视角", @"sprint":@"冲刺", @"jump":@"跳跃", @"sneak":@"潜行",
             @"attack":@"攻击", @"use":@"使用", @"chat":@"聊天", @"settings":@"隐藏界面",
             @"offhand":@"切换副手", @"shield":@"举盾", @"keyboard":@"系统键盘"}[key] ?: NCLRKeypadCaption(key);
}

static UIImage *NCLRKeypadArt(NSString *key) {
    NSString *name = [NCLRKeymap.shared artForKey:key];
    if (!name.length || ![name.lastPathComponent isEqual:name] || ![name.pathExtension.lowercaseString isEqual:@"png"]) return nil;
    NSString *path = [[NCLRInstanceConfigHome() stringByAppendingPathComponent:@"touchpad-backgrounds"]
                      stringByAppendingPathComponent:name];
    static NSCache *cache;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ cache = [NSCache new]; cache.countLimit = 48; });
    UIImage *image = [cache objectForKey:path];
    if (!image) {
        image = [UIImage imageWithContentsOfFile:path];
        if (image) [cache setObject:image forKey:path];
    }
    return image;
}

static CGRect NCLRKeyFace(CGRect frame, BOOL square) {
    if (square) return frame;
    CGFloat side = MIN(frame.size.width, frame.size.height);
    return CGRectMake(CGRectGetMidX(frame) - side / 2, CGRectGetMidY(frame) - side / 2, side, side);
}

static void NCLRDrawKeyFace(CGRect frame, CGFloat viewportHeight, BOOL square, BOOL pressed, NSString *label) {
    CGRect face = NCLRKeyFace(frame, square);
    if (CGRectIsEmpty(face)) return;
    CGFloat shortSide = MIN(face.size.width, face.size.height);
    CGFloat radius = square ? MIN(shortSide * 0.112, viewportHeight * 0.01435) : shortSide / 2;
    CGFloat stroke = MIN(shortSide * 0.10, viewportHeight * (pressed ? 0.0061 : 0.00437));
    UIColor *outline = pressed ? [UIColor colorWithRed:0.93 green:0.95 blue:0.97 alpha:1]
                               : [UIColor colorWithRed:0.831 green:0.855 blue:0.875 alpha:0.61];
    for (NSInteger pass = 0; pass < 2; pass++) {
        CGFloat line = pass == 0 ? stroke : stroke * 0.42;
        CGFloat inset = line / 2 + (pass == 0 ? 0 : stroke);
        UIBezierPath *path = [UIBezierPath bezierPathWithRoundedRect:CGRectInset(face, inset, inset)
                                                       cornerRadius:MAX(0, radius - inset)];
        path.lineWidth = line;
        [(pass == 0 ? outline : [UIColor colorWithWhite:0.09 alpha:0.33]) setStroke];
        [path stroke];
    }
    if (!label.length) return;
    CGFloat fontSize = MIN(viewportHeight * 0.0355, face.size.height * 0.53);
    UIFont *font = [UIFont monospacedSystemFontOfSize:fontSize weight:UIFontWeightMedium];
    CGFloat textWidth = [label sizeWithAttributes:@{NSFontAttributeName:font}].width;
    CGFloat limit = face.size.width * (square ? 0.85 : 0.79);
    if (textWidth > limit) font = [font fontWithSize:fontSize * limit / textWidth];
    NSShadow *shadow = [NSShadow new];
    shadow.shadowColor = [UIColor colorWithWhite:0.04 alpha:0.85];
    shadow.shadowOffset = CGSizeMake(font.pointSize * 0.055, font.pointSize * 0.08);
    shadow.shadowBlurRadius = font.pointSize * 0.11;
    NSDictionary *attributes = @{NSFontAttributeName:font, NSForegroundColorAttributeName:UIColor.whiteColor,
                                 NSShadowAttributeName:shadow};
    CGSize size = [label sizeWithAttributes:attributes];
    [label drawAtPoint:CGPointMake(CGRectGetMidX(face) - size.width / 2, CGRectGetMidY(face) - size.height / 2)
        withAttributes:attributes];
}

static void NCLRDrawKeycap(NSString *key, CGRect frame, CGFloat viewportHeight, BOOL pressed, BOOL editing) {
    if (!key.length || CGRectIsEmpty(frame)) return;
    NCLRKeymap *map = NCLRKeymap.shared;
    CGFloat opacity = [map opacityForKey:key];
    if (editing) opacity = [map isHidden:key] ? 0.24 : NCLRKeypadEditorAlpha(opacity);
    if (opacity <= 0) return;
    CGContextRef context = UIGraphicsGetCurrentContext();
    CGContextSaveGState(context);
    CGContextSetAlpha(context, opacity);
    BOOL square = map.buttonStyle == 1;
    UIImage *art = NCLRKeypadArt(key);
    if (art) {
        [art drawInRect:frame];
    } else if ([key isEqual:@"move"]) {
        if ([map.touchMode isEqual:@"dpad"]) {
            CGFloat width = frame.size.width / 3, height = frame.size.height / 3;
            CGPoint cells[] = {{1,0}, {0,1}, {2,1}, {1,2}};
            NSArray *titles = @[@"^", @"<", @">", @"v"];
            for (NSInteger index = 0; index < 4; index++) {
                CGRect cell = CGRectMake(frame.origin.x + cells[index].x * width,
                                         frame.origin.y + cells[index].y * height, width, height);
                NCLRDrawKeyFace(cell, viewportHeight, square, pressed, titles[index]);
            }
        } else {
            CGRect stick = NCLRKeyFace(frame, NO);
            CGFloat inset = stick.size.width * 0.33;
            NCLRDrawKeyFace(stick, viewportHeight, NO, NO, nil);
            NCLRDrawKeyFace(CGRectInset(stick, inset, inset), viewportHeight, NO, pressed, nil);
        }
    } else {
        NCLRDrawKeyFace(frame, viewportHeight, square, pressed, NCLRKeypadCaption(key));
    }
    CGContextRestoreGState(context);
}

@interface NCLRKeycapButton : UIButton
@property (nonatomic) CGFloat viewportHeight;
@property (nonatomic) BOOL editingKey;
@property (nonatomic) BOOL sample;
@end

@implementation NCLRKeycapButton
- (instancetype)initWithFrame:(CGRect)frame {
    if ((self = [super initWithFrame:frame])) {
        self.opaque = NO;
        self.backgroundColor = UIColor.clearColor;
        self.contentMode = UIViewContentModeRedraw;
        self.multipleTouchEnabled = YES;
    }
    return self;
}
- (void)setHighlighted:(BOOL)highlighted {
    [super setHighlighted:highlighted];
    [self setNeedsDisplay];
}
- (void)drawRect:(CGRect)dirty {
    NSString *key = self.accessibilityIdentifier;
    if (!key.length) return;
    CGFloat height = self.viewportHeight;
    CGRect frame = self.bounds;
    if (self.sample) {
        CGRect layout = NCLRKeypadBounds(key, CGSizeMake(200, 100));
        if (CGRectIsEmpty(layout)) return;
        CGFloat factor = MIN(frame.size.width / layout.size.width, frame.size.height / layout.size.height);
        height = 100 * factor;
        frame = CGRectMake((frame.size.width - layout.size.width * factor) / 2,
                           (frame.size.height - layout.size.height * factor) / 2,
                           layout.size.width * factor, layout.size.height * factor);
    }
    if ([key hasPrefix:@"pointer."]) {
        NCLRDrawKeyFace(frame, height, NCLRKeymap.shared.buttonStyle == 1, self.highlighted,
                        [key substringFromIndex:8]);
    } else {
        NCLRDrawKeycap(key, frame, height, self.highlighted, self.editingKey);
    }
    if (self.sample && !NCLRDarkMode && !NCLRKeypadArt(key)) {
        // Keep the inspector thumbnail transparent even over a white card.
        [UIColor.labelColor setFill];
        UIRectFillUsingBlendMode(self.bounds, kCGBlendModeSourceIn);
    }
}
@end

@implementation NCLRKeymapController

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = NCLRColor(0.02, 0.02, 0.02, 1.0);
    self.previewButtons = [NSMutableDictionary dictionary];
    self.undoStack = [NSMutableArray array];
    self.redoStack = [NSMutableArray array];
    [self setupPage];
    self.view.backgroundColor = NCLRCanvas();
    self.scroll.delaysContentTouches = NO;
    self.stack.spacing = 8;

    UIView *menu = [self card];
    self.menuToggle = [self button:@"收起触控设置  ▴" action:@selector(toggleMenu) primary:NO];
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
    NCLRStyleLayoutSlider(self.sizeSlider);
    self.sizeSlider.minimumTrackTintColor = NCLRDarkMode ? NCLRLayoutAccent() : NCLRAccent();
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
    self.sensitivitySlider.maximumValue = NCLRTouchpadMaximumSensitivity;
    self.sensitivitySlider.value = NCLRKeymap.shared.sensitivity;
    NCLRStyleLayoutSlider(self.sensitivitySlider);
    self.sensitivitySlider.minimumTrackTintColor = NCLRDarkMode ? NCLRLayoutAccent() : NCLRAccent();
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
    NCLRStyleLayoutSlider(self.deadzoneSlider);
    self.deadzoneSlider.minimumTrackTintColor = NCLRDarkMode ? NCLRLayoutAccent() : NCLRAccent();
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
    self.styleButtons = @[[self shapeButton:@"方框" symbol:@"square" style:1],
                          [self shapeButton:@"圆形" symbol:@"circle" style:0]];
    [self syncShapeButtons];
    UILabel *menuPairSizeLabel = [self label:@"菜单 L/R 大小" size:12.0 weight:UIFontWeightSemibold
                                      color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.menuPairSizeSlider = [[UISlider alloc] init];
    self.menuPairSizeSlider.translatesAutoresizingMaskIntoConstraints = NO;
    self.menuPairSizeSlider.minimumValue = 0.5f;
    self.menuPairSizeSlider.maximumValue = 2.0f;
    self.menuPairSizeSlider.value = [NCLRKeymap.shared menuButtonScaleForController:@"keypad"];
    NCLRStyleLayoutSlider(self.menuPairSizeSlider);
    self.menuPairSizeSlider.minimumTrackTintColor = NCLRDarkMode ? NCLRLayoutAccent() : NCLRAccent();
    self.menuPairSizeSlider.accessibilityLabel = @"菜单 L/R 大小";
    self.menuPairSizeSlider.accessibilityValue = [NSString stringWithFormat:@"%.2fx", self.menuPairSizeSlider.value];
    [self.menuPairSizeSlider addTarget:self action:@selector(menuPairSizeChanged:)
                      forControlEvents:UIControlEventValueChanged];
    self.menuPairSizeValue = [self label:[NSString stringWithFormat:@"%.2fx", self.menuPairSizeSlider.value]
                                    size:11.0 weight:UIFontWeightSemibold
                                   color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    self.menuPairSizeValue.textAlignment = NSTextAlignmentRight;
    UIStackView *menuPairSizeRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[menuPairSizeLabel, self.menuPairSizeSlider, self.menuPairSizeValue]];
    menuPairSizeRow.axis = UILayoutConstraintAxisHorizontal;
    menuPairSizeRow.spacing = 10.0;
    menuPairSizeRow.alignment = UIStackViewAlignmentCenter;
    menuPairSizeRow.translatesAutoresizingMaskIntoConstraints = NO;
    [self.menuPairSizeValue.widthAnchor constraintEqualToConstant:48.0].active = YES;
    UIStackView *settings = [[UIStackView alloc] initWithArrangedSubviews:
        @[self.presetControl, menuPairSizeRow, self.sizeRow,
          self.modeControl, dynamicRow, leftRow, sprintRow, sensitivityRow,
          deadzoneRow, sprintButtonRow, iconLabelsRow]];
    settings.axis = UILayoutConstraintAxisVertical;
    settings.spacing = 8.0;
    menu.hidden = YES;
    self.touchSettings = menu;
    UIStackView *menuStack = [[UIStackView alloc] initWithArrangedSubviews:@[self.menuToggle, settings]];
    menuStack.axis = UILayoutConstraintAxisVertical;
    menuStack.spacing = 8.0;
    menuStack.translatesAutoresizingMaskIntoConstraints = NO;
    [menu addSubview:menuStack];
    NSLayoutConstraint *menuBottom = [menuStack.bottomAnchor constraintEqualToAnchor:menu.bottomAnchor constant:-10];
    menuBottom.priority = 999;
    [NSLayoutConstraint activateConstraints:@[
        [menuStack.leadingAnchor constraintEqualToAnchor:menu.leadingAnchor constant:12.0],
        [menuStack.trailingAnchor constraintEqualToAnchor:menu.trailingAnchor constant:-12.0],
        [menuStack.topAnchor constraintEqualToAnchor:menu.topAnchor constant:10.0],
        menuBottom,
    ]];
    UIView *previewCard = [self card];
    self.canvasStatus = [self label:@"按键编辑  ·  keypad" size:17 weight:UIFontWeightBold
                              color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.canvasStatus.numberOfLines = 1;
    self.canvasStatus.accessibilityTraits |= UIAccessibilityTraitHeader;
    self.canvasStatus.lineBreakMode = NSLineBreakByTruncatingTail;
    self.undoTool = [self canvasTool:@"arrow.uturn.backward" label:@"撤销" action:@selector(undoTapped)];
    self.redoTool = [self canvasTool:@"arrow.uturn.forward" label:@"重做" action:@selector(redoTapped)];
    UIButton *keyboardTool = [self canvasTool:@"keyboard" label:@"编辑系统键盘按钮位置"
                                       action:@selector(editKeyboardOverlay)];
    UIButton *play = [self button:@"游戏预览" action:@selector(playPreview) primary:YES];
    play.titleLabel.font = [UIFont systemFontOfSize:14 weight:UIFontWeightSemibold];
    [play setImage:[UIImage systemImageNamed:@"play"] forState:UIControlStateNormal];
    [play setPreferredSymbolConfiguration:[UIImageSymbolConfiguration configurationWithPointSize:13]
                            forImageInState:UIControlStateNormal];
    [play setTitle:@" 游戏预览" forState:UIControlStateNormal];
    play.accessibilityLabel = @"游戏预览";
    play.tintColor = [play titleColorForState:UIControlStateNormal];
    [play.widthAnchor constraintEqualToConstant:100].active = YES;
    self.canvasClose = [self canvasTool:@"arrow.up.left.and.arrow.down.right" label:@"全屏编辑" action:@selector(toggleCanvas)];
    UIButton *more = [self canvasTool:@"ellipsis" label:@"更多布局操作" action:NULL];
    __weak typeof(self) weakEditor = self;
    more.menu = [UIMenu menuWithChildren:@[
        [UIAction actionWithTitle:@"查看隐藏按键" image:[UIImage systemImageNamed:@"eye.slash"] identifier:nil
                         handler:^(__kindof UIAction *action) { [weakEditor chooseHiddenKey]; }],
        [UIAction actionWithTitle:@"触控设置" image:[UIImage systemImageNamed:@"slider.horizontal.3"] identifier:nil
                         handler:^(__kindof UIAction *action) { [weakEditor toggleMenu]; }],
        [UIAction actionWithTitle:@"导入布局" image:[UIImage systemImageNamed:@"square.and.arrow.down"] identifier:nil
                         handler:^(__kindof UIAction *action) { [weakEditor importKeymap]; }],
        [UIAction actionWithTitle:@"导出布局" image:[UIImage systemImageNamed:@"square.and.arrow.up"] identifier:nil
                         handler:^(__kindof UIAction *action) { [weakEditor exportKeymap]; }],
        [UIAction actionWithTitle:@"重置布局" image:[UIImage systemImageNamed:@"arrow.counterclockwise"] identifier:nil
                         handler:^(__kindof UIAction *action) { [weakEditor resetLayoutTapped]; }],
    ]];
    more.showsMenuAsPrimaryAction = YES;
    UIButton *addKeyTool = [self canvasTool:@"plus" label:@"添加触控键" action:@selector(addKeyTapped)];
    // Keep the actions reachable on narrow displays without shrinking the hit targets.
    UIStackView *toolbar = [[UIStackView alloc] initWithArrangedSubviews:
        @[self.undoTool, self.redoTool, addKeyTool, keyboardTool, more, self.canvasClose, play]];
    toolbar.spacing = 2;
    toolbar.alignment = UIStackViewAlignmentCenter;
    toolbar.translatesAutoresizingMaskIntoConstraints = NO;
    UIScrollView *tools = [[UIScrollView alloc] init];
    tools.showsHorizontalScrollIndicator = NO;
    tools.delaysContentTouches = NO;
    tools.contentInsetAdjustmentBehavior = UIScrollViewContentInsetAdjustmentNever;
    [tools addSubview:toolbar];
    UIButton *save = [self button:@"保存" action:@selector(saveKeymap) primary:YES];
    UIButton *exit = [self button:@"退出" action:@selector(exitKeymap) primary:NO];
    UIStackView *header = [[UIStackView alloc] initWithArrangedSubviews:
        @[self.canvasStatus, tools, exit, save]];
    header.spacing = 8;
    header.alignment = UIStackViewAlignmentCenter;
    header.layoutMarginsRelativeArrangement = YES;
    header.directionalLayoutMargins = NSDirectionalEdgeInsetsZero;
    [self.stack addArrangedSubview:header];
    [self.stack addArrangedSubview:menu];
    NSLayoutConstraint *fitTools = [tools.widthAnchor constraintEqualToAnchor:toolbar.widthAnchor];
    fitTools.priority = UILayoutPriorityDefaultHigh;
    [self.canvasStatus setContentCompressionResistancePriority:UILayoutPriorityDefaultLow
                                                      forAxis:UILayoutConstraintAxisHorizontal];
    [NSLayoutConstraint activateConstraints:@[
        [header.heightAnchor constraintEqualToConstant:44],
        [save.widthAnchor constraintEqualToConstant:64],
        [exit.widthAnchor constraintEqualToConstant:60],
        [self.canvasStatus.widthAnchor constraintGreaterThanOrEqualToConstant:56],
        [tools.heightAnchor constraintEqualToConstant:44],
        [toolbar.leadingAnchor constraintEqualToAnchor:tools.contentLayoutGuide.leadingAnchor],
        [toolbar.trailingAnchor constraintEqualToAnchor:tools.contentLayoutGuide.trailingAnchor],
        [toolbar.topAnchor constraintEqualToAnchor:tools.contentLayoutGuide.topAnchor],
        [toolbar.bottomAnchor constraintEqualToAnchor:tools.contentLayoutGuide.bottomAnchor],
        fitTools,
    ]];
    [self updateCanvasTools];
    NCLRKeyCanvas *keyCanvas = [[NCLRKeyCanvas alloc] init];
    keyCanvas.accessibilityIdentifier = @"nclr.keypad.canvas";
    __weak typeof(self) weakLayout = self;
    keyCanvas.layoutKeys = ^{ [weakLayout layoutPreviewKeys]; };
    self.preview = keyCanvas;
    self.preview.translatesAutoresizingMaskIntoConstraints = NO;
    self.preview.contentMode = UIViewContentModeRedraw;
    self.preview.layer.cornerRadius = 12.0;
    self.preview.clipsToBounds = YES;
    self.layoutScreenControl = [[UISegmentedControl alloc] initWithItems:@[@"游戏内", @"背包", @"暂停"]];
    self.layoutScreenControl.translatesAutoresizingMaskIntoConstraints = NO;
    self.layoutScreenControl.selectedSegmentIndex = 0;
    self.layoutScreenControl.accessibilityLabel = @"选择触控布局界面";
    [self.layoutScreenControl addTarget:self action:@selector(layoutScreenChanged)
                       forControlEvents:UIControlEventValueChanged];
    self.sceneBar = [keyCanvas sceneBar:self.layoutScreenControl];
    self.sceneBar.translatesAutoresizingMaskIntoConstraints = NO;
    [previewCard addSubview:self.sceneBar];
    [previewCard addSubview:self.preview];
    self.previewCard = previewCard;
    self.previewHeight = [self.preview.heightAnchor constraintEqualToConstant:200.0];
    self.previewHeight.priority = 750.0;
    self.previewTop = [self.preview.topAnchor constraintEqualToAnchor:previewCard.topAnchor constant:48];
    [NSLayoutConstraint activateConstraints:@[
        [self.preview.centerXAnchor constraintEqualToAnchor:previewCard.centerXAnchor],
        [self.sceneBar.leadingAnchor constraintEqualToAnchor:previewCard.leadingAnchor constant:10],
        [self.sceneBar.trailingAnchor constraintEqualToAnchor:previewCard.trailingAnchor constant:-10],
        [self.sceneBar.topAnchor constraintEqualToAnchor:previewCard.topAnchor constant:6],
        [self.sceneBar.heightAnchor constraintEqualToConstant:36],
        [self.layoutScreenControl.heightAnchor constraintEqualToConstant:32],
        self.previewTop,
        [self.preview.widthAnchor constraintLessThanOrEqualToAnchor:previewCard.widthAnchor constant:-24.0],
        [self.preview.bottomAnchor constraintEqualToAnchor:previewCard.bottomAnchor constant:-10.0],
        self.previewHeight,
    ]];
    [self updateCanvasAspect];
    self.zonePreview = [CAShapeLayer layer];
    self.zonePreview.fillColor = [UIColor.systemTealColor colorWithAlphaComponent:0.22].CGColor;
    self.zonePreview.strokeColor = UIColor.systemTealColor.CGColor;
    self.zonePreview.masksToBounds = YES;
    [self.preview.layer addSublayer:self.zonePreview];
    [self updateCanvasTools];

    self.selection = [[UIView alloc] initWithFrame:CGRectZero];
    self.selection.userInteractionEnabled = NO;
    self.selection.backgroundColor = UIColor.clearColor;
    self.selection.layer.borderWidth = 1.0;
    self.selection.layer.borderColor = NCLRLayoutAccent().CGColor;
    self.selection.layer.cornerRadius = 6.0;
    self.selection.hidden = YES;
    [self.preview addSubview:self.selection];

    self.resizeHandle = [[UIView alloc] initWithFrame:CGRectMake(0, 0, 22, 22)];
    keyCanvas.resizeHandle = self.resizeHandle;
    UIView *dot = [[UIView alloc] initWithFrame:CGRectMake(7, 7, 8, 8)];
    dot.userInteractionEnabled = NO;
    dot.backgroundColor = NCLRLayoutAccent();
    dot.layer.cornerRadius = 4;
    dot.layer.borderWidth = 0.75;
    dot.layer.borderColor = UIColor.blackColor.CGColor;
    [self.resizeHandle addSubview:dot];
    self.resizeHandle.hidden = YES;
    self.resizeHandle.userInteractionEnabled = YES;
    [self.resizeHandle addGestureRecognizer:[[UIPanGestureRecognizer alloc] initWithTarget:self
                                                                                   action:@selector(resizeKey:)]];
    [self.preview addSubview:self.resizeHandle];

    // The menu pointer's pair, on the same canvas as the controls: the same
    // drag places it, and each controller keeps its own two places.
    self.menuLeftCanvasButton = [self menuPairCanvasButton:@"L"];
    self.menuRightCanvasButton = [self menuPairCanvasButton:@"R"];
    [self.preview addSubview:self.menuLeftCanvasButton];
    [self.preview addSubview:self.menuRightCanvasButton];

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
    UILabel *keyOpacityLabel = [self label:@"不透明度" size:12.0 weight:UIFontWeightSemibold
                                       color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.keyOpacitySlider = [[UISlider alloc] init];
    self.keyOpacitySlider.minimumValue = 0.0f;
    self.keyOpacitySlider.maximumValue = 1.0f;
    self.keyOpacitySlider.value = 1.0f;
    self.keyOpacitySlider.enabled = NO;
    self.keyOpacitySlider.accessibilityLabel = @"按键不透明度";
    self.keyOpacitySlider.minimumTrackTintColor = NCLRColor(0.95, 0.95, 0.95, 1.0);
    [self.keyOpacitySlider addTarget:self action:@selector(keySizeEditingStarted)
                    forControlEvents:UIControlEventTouchDown];
    [self.keyOpacitySlider addTarget:self action:@selector(keySizeEditingFinished)
                    forControlEvents:UIControlEventTouchUpInside | UIControlEventTouchUpOutside |
                                     UIControlEventTouchCancel];
    [self.keyOpacitySlider addTarget:self action:@selector(keyOpacityChanged:)
                    forControlEvents:UIControlEventValueChanged];
    self.keyOpacityValue = [self label:@"100%" size:11.0 weight:UIFontWeightSemibold
                                  color:NCLRColor(0.95, 0.95, 0.95, 1.0)];
    self.keyOpacityValue.textAlignment = NSTextAlignmentRight;
    [self.keyOpacityValue.widthAnchor constraintEqualToConstant:48.0].active = YES;
    UIStackView *keyOpacityRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[keyOpacityLabel, self.keyOpacitySlider, self.keyOpacityValue]];
    keyOpacityRow.axis = UILayoutConstraintAxisHorizontal;
    keyOpacityRow.spacing = 10.0;
    keyOpacityRow.alignment = UIStackViewAlignmentCenter;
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
    self.keyEditTitle.font = [UIFont systemFontOfSize:15 weight:UIFontWeightSemibold];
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
    self.keyCoordinates.textColor = UIColor.secondaryLabelColor;
    self.keyCoordinates.adjustsFontSizeToFitWidth = YES;
    self.keyCoordinates.minimumScaleFactor = 0.76;
    self.keyCoordinates.numberOfLines = 1;
    UIStackView *summary = [[UIStackView alloc] initWithArrangedSubviews:@[self.keyEditTitle, self.keyCoordinates]];
    summary.axis = UILayoutConstraintAxisVertical;
    summary.spacing = 4;
    NCLRKeycapButton *sample = [[NCLRKeycapButton alloc] initWithFrame:CGRectZero];
    sample.sample = YES;
    sample.editingKey = YES;
    sample.userInteractionEnabled = NO;
    sample.isAccessibilityElement = NO;
    [sample.widthAnchor constraintEqualToConstant:44].active = YES;
    [sample.heightAnchor constraintEqualToConstant:44].active = YES;
    self.keySample = sample;
    UIStackView *summaryRow = [[UIStackView alloc] initWithArrangedSubviews:@[summary, sample]];
    summaryRow.spacing = 6;
    summaryRow.alignment = UIStackViewAlignmentCenter;
    self.keyWidthSlider.accessibilityLabel = @"宽度";
    self.keySizeSlider.accessibilityLabel = @"高度";
    for (UISlider *slider in @[self.keySizeSlider, self.keyWidthSlider, self.keyOpacitySlider]) {
        NCLRStyleLayoutSlider(slider);
        slider.minimumTrackTintColor = NCLRDarkMode ? NCLRLayoutAccent() : NCLRAccent();
    }
    NSMutableArray<UIView *> *inspector = [@[summaryRow, keyWidthRow, keySizeRow, keyOpacityRow] mutableCopy];
    UIView *coordinateGap = [UIView new];
    [coordinateGap.heightAnchor constraintEqualToConstant:12.0].active = YES;
    [inspector addObject:coordinateGap];
    for (NSString *axis in @[@"X", @"Y"]) {
        UISlider *slider = [[UISlider alloc] init];
        slider.minimumValue = 0.025;
        slider.maximumValue = 0.975;
        NCLRStyleLayoutSlider(slider);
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
    UILabel *keyLabelTitle = [self label:@"标签" size:12.0 weight:UIFontWeightSemibold
                                   color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    self.keyLabelField = [[UITextField alloc] init];
    self.keyLabelField.placeholder = @"按键上的文字（留空用键名）";
    self.keyLabelField.textColor = UIColor.labelColor;
    self.keyLabelField.tintColor = NCLRAccent();
    self.keyLabelField.font = [UIFont systemFontOfSize:13.0 weight:UIFontWeightMedium];
    self.keyLabelField.borderStyle = UITextBorderStyleRoundedRect;
    self.keyLabelField.enabled = NO;
    self.keyLabelField.accessibilityLabel = @"按键标签";
    [self.keyLabelField addTarget:self action:@selector(keyLabelChanged:)
                 forControlEvents:UIControlEventEditingChanged];
    self.keyArtButton = [self button:@"选择图片" action:@selector(pickKeyArt) primary:NO];
    self.keyArtButton.titleLabel.font = [UIFont systemFontOfSize:13.0 weight:UIFontWeightSemibold];
    self.keyArtButton.enabled = NO;
    UIStackView *keyLabelRow = [[UIStackView alloc] initWithArrangedSubviews:
        @[keyLabelTitle, self.keyLabelField]];
    keyLabelRow.axis = UILayoutConstraintAxisHorizontal;
    keyLabelRow.spacing = 10.0;
    keyLabelRow.alignment = UIStackViewAlignmentCenter;
    [keyLabelRow.heightAnchor constraintGreaterThanOrEqualToConstant:36.0].active = YES;
    self.zoneEditor = [[NCLRJoystickZoneEditor alloc] initWithFrame:CGRectZero];
    self.zoneEditor.hidden = YES;
    self.zoneEditor.changed = ^(BOOL enabled, CGFloat scale, BOOL finished) {
        typeof(self) editor = weakLayout;
        if (!editor || ![editor.selectedKey isEqual:@"move"]) return;
        if (!editor.zoneUndo) editor.zoneUndo = [editor keyLayoutSnapshot];
        NCLRKeymap.shared.joystickSafeZone = enabled;
        NCLRKeymap.shared.joystickSafeScale = scale;
        [editor.preview setNeedsLayout];
        if (finished) {
            [editor pushUndo:editor.zoneUndo];
            editor.zoneUndo = nil;
            [NCLRKeymap.shared save];
        }
    };
    [inspector addObjectsFromArray:@[self.zoneEditor, keyLabelRow,
                                      self.keyArtButton, keyVisibleRow, self.triggerControl,
                                      swipeThroughRow, self.deleteKeyButton]];
    UIStackView *keyStack = [[UIStackView alloc] initWithArrangedSubviews:inspector];
    keyStack.axis = UILayoutConstraintAxisVertical;
    keyStack.spacing = 5.0;
    keyStack.translatesAutoresizingMaskIntoConstraints = NO;
    [keyCard addSubview:keyStack];
    [NSLayoutConstraint activateConstraints:@[
        [keyStack.leadingAnchor constraintEqualToAnchor:keyCard.leadingAnchor constant:16.0],
        [keyStack.trailingAnchor constraintEqualToAnchor:keyCard.trailingAnchor constant:-16.0],
        [keyStack.topAnchor constraintEqualToAnchor:keyCard.topAnchor constant:14.0],
        [keyStack.bottomAnchor constraintEqualToAnchor:keyCard.bottomAnchor constant:-14.0],
    ]];
    UIView *styleCard = [self card];
    UILabel *styleTitle = [self label:@"按键样式" size:15.0 weight:UIFontWeightSemibold
                                 color:NCLRColor(0.94, 0.94, 0.94, 1.0)];
    UIStackView *shapes = [[UIStackView alloc] initWithArrangedSubviews:self.styleButtons];
    shapes.spacing = 8;
    shapes.distribution = UIStackViewDistributionFillEqually;
    UIStackView *styleStack = [[UIStackView alloc] initWithArrangedSubviews:@[styleTitle, shapes]];
    styleStack.axis = UILayoutConstraintAxisVertical;
    styleStack.spacing = 7.0;
    styleStack.translatesAutoresizingMaskIntoConstraints = NO;
    [styleCard addSubview:styleStack];
    [NSLayoutConstraint activateConstraints:@[
        [styleStack.leadingAnchor constraintEqualToAnchor:styleCard.leadingAnchor constant:16.0],
        [styleStack.trailingAnchor constraintEqualToAnchor:styleCard.trailingAnchor constant:-16.0],
        [styleStack.topAnchor constraintEqualToAnchor:styleCard.topAnchor constant:10.0],
        [styleStack.bottomAnchor constraintEqualToAnchor:styleCard.bottomAnchor constant:-10.0],
    ]];
    // The inspector's content height must not stretch the canvas column.
    UIScrollView *inspectorScroll = [[UIScrollView alloc] init];
    inspectorScroll.contentInsetAdjustmentBehavior = UIScrollViewContentInsetAdjustmentNever;
    inspectorScroll.delaysContentTouches = NO;
    inspectorScroll.layer.cornerRadius = 18;
    inspectorScroll.backgroundColor = UIColor.clearColor;
    UIStackView *inspectorCards = [[UIStackView alloc] initWithArrangedSubviews:@[styleCard, keyCard]];
    inspectorCards.axis = UILayoutConstraintAxisVertical;
    inspectorCards.spacing = 10.0;
    inspectorCards.translatesAutoresizingMaskIntoConstraints = NO;
    [inspectorScroll addSubview:inspectorCards];
    [NSLayoutConstraint activateConstraints:@[
        [inspectorCards.leadingAnchor constraintEqualToAnchor:inspectorScroll.contentLayoutGuide.leadingAnchor],
        [inspectorCards.trailingAnchor constraintEqualToAnchor:inspectorScroll.contentLayoutGuide.trailingAnchor],
        [inspectorCards.topAnchor constraintEqualToAnchor:inspectorScroll.contentLayoutGuide.topAnchor],
        [inspectorCards.bottomAnchor constraintEqualToAnchor:inspectorScroll.contentLayoutGuide.bottomAnchor],
        [inspectorCards.widthAnchor constraintEqualToAnchor:inspectorScroll.frameLayoutGuide.widthAnchor],
    ]];
    self.editorInspector = inspectorScroll;
    self.inspectorWidth = [inspectorScroll.widthAnchor constraintEqualToConstant:222];
    self.stackedInspectorHeight = [inspectorScroll.heightAnchor constraintEqualToAnchor:inspectorCards.heightAnchor];
    self.stackedInspectorHeight.priority = 999;
    self.stackedInspectorHeight.active = YES;
    self.editorWorkspace = [[UIStackView alloc] initWithArrangedSubviews:@[previewCard, inspectorScroll]];
    self.editorWorkspace.axis = UILayoutConstraintAxisVertical;
    self.editorWorkspace.spacing = 12;
    [self.stack addArrangedSubview:self.editorWorkspace];
    [self selectKey:@"jump"];
}

- (UIButton *)shapeButton:(NSString *)title symbol:(NSString *)symbol style:(NSInteger)style {
    UIButtonConfiguration *configuration = UIButtonConfiguration.plainButtonConfiguration;
    configuration.title = title;
    configuration.image = [UIImage systemImageNamed:symbol];
    configuration.imagePadding = 7;
    configuration.contentInsets = NSDirectionalEdgeInsetsMake(4, 5, 4, 5);
    configuration.preferredSymbolConfigurationForImage = [UIImageSymbolConfiguration configurationWithPointSize:14];
    configuration.titleTextAttributesTransformer = ^NSDictionary *(NSDictionary *incoming) {
        NSMutableDictionary *attributes = [incoming mutableCopy];
        attributes[NSFontAttributeName] = [UIFont systemFontOfSize:14 weight:UIFontWeightSemibold];
        return attributes;
    };
    UIButton *button = [UIButton buttonWithConfiguration:configuration primaryAction:nil];
    button.tag = style;
    button.accessibilityLabel = title;
    button.layer.cornerRadius = 10;
    button.layer.borderWidth = 1;
    [button.heightAnchor constraintEqualToConstant:42].active = YES;
    [button addTarget:self action:@selector(styleChanged:) forControlEvents:UIControlEventTouchUpInside];
    return button;
}

- (void)syncShapeButtons {
    for (UIButton *button in self.styleButtons) {
        BOOL selected = button.tag == NCLRKeymap.shared.buttonStyle;
        UIColor *accent = NCLRDarkMode ? NCLRLayoutAccent() : NCLRAccent();
        button.tintColor = selected ? accent : UIColor.secondaryLabelColor;
        UIColor *border = NCLRDarkMode ? [UIColor colorWithWhite:0.34 alpha:1] : UIColor.lightGrayColor;
        button.layer.borderColor = (selected ? accent : border).CGColor;
        button.accessibilityTraits = UIAccessibilityTraitButton | (selected ? UIAccessibilityTraitSelected : 0);
    }
}

- (void)updateCanvasAspect {
    CGFloat aspect = NCLRGameViewportAspect(self.view);
    if (fabs(self.canvasAspect.multiplier - aspect) < 0.0001) return;
    self.canvasAspect.active = NO;
    self.canvasAspect = [self.preview.widthAnchor constraintEqualToAnchor:self.preview.heightAnchor multiplier:aspect];
    self.canvasAspect.active = YES;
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
        NCLRKeycapButton *button = [[NCLRKeycapButton alloc] initWithFrame:CGRectZero];
        button.accessibilityIdentifier = key;
        button.editingKey = YES;
        [button addGestureRecognizer:[[UIPanGestureRecognizer alloc] initWithTarget:self
                                                                            action:@selector(dragKey:)]];
        [button addGestureRecognizer:[[UITapGestureRecognizer alloc] initWithTarget:self
                                                                              action:@selector(tapKey:)]];
        [self.preview addSubview:button];
        self.previewButtons[key] = button;
    }
    for (NSString *key in self.previewButtons.allKeys) {
        if ([canvasKeys containsObject:key]) continue;
        [self.previewButtons[key] removeFromSuperview];
        [self.previewButtons removeObjectForKey:key];
    }
    [self.preview bringSubviewToFront:self.selection];
    [self.preview bringSubviewToFront:self.resizeHandle];
    [self.preview setNeedsLayout];
}

- (void)chooseHiddenKey {
    NCLRKeymap *map = NCLRKeymap.shared;
    NSMutableSet *hidden = [map.hiddenKeys mutableCopy];
    [hidden minusSet:map.deletedKeys];
    [hidden intersectSet:[NSSet setWithArray:self.previewButtons.allKeys]];
    UIAlertController *sheet = [UIAlertController alertControllerWithTitle:@"隐藏按键"
        message:hidden.count ? @"选择要编辑的按键，可在属性中重新开启显示。" : @"当前没有隐藏按键。"
        preferredStyle:UIAlertControllerStyleActionSheet];
    for (NSString *key in [hidden.allObjects sortedArrayUsingSelector:@selector(compare:)]) {
        [sheet addAction:[UIAlertAction actionWithTitle:NCLRKeypadTitle(key) style:UIAlertActionStyleDefault
            handler:^(UIAlertAction *action) {
                self.layoutScreenControl.selectedSegmentIndex = 0;
                [self selectKey:key];
            }]];
    }
    [sheet addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
    sheet.popoverPresentationController.sourceView = self.canvasStatus;
    sheet.popoverPresentationController.sourceRect = self.canvasStatus.bounds;
    [self presentViewController:sheet animated:YES completion:nil];
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    CGFloat width = CGRectGetWidth(self.view.bounds);
    [self updateCanvasAspect];
    CGFloat margin = MAX(12, MAX(self.view.safeAreaInsets.left, self.view.safeAreaInsets.right));
    self.stackLeading.constant = margin;
    self.stackTrailing.constant = -margin;
    BOOL wide = !self.canvasFullscreen && width - margin * 2 >= 590;
    self.inspectorWidth.constant = MIN(300, MAX(208, (width - margin * 2) * 0.275));
    UILayoutConstraintAxis axis = wide ? UILayoutConstraintAxisHorizontal : UILayoutConstraintAxisVertical;
    if (self.editorWorkspace.axis != axis) {
        self.inspectorWidth.active = NO;
        self.stackedInspectorHeight.active = NO;
        self.editorWorkspace.axis = axis;
        self.inspectorWidth.active = wide;
    }
    self.stackedInspectorHeight.active = !wide && !self.canvasFullscreen;
    // Reserve the page inset, action row, spacing, scene picker and card padding.
    UIEdgeInsets insets = self.scroll.adjustedContentInset;
    CGFloat available = CGRectGetHeight(self.scroll.bounds) - insets.top - insets.bottom
                      - 18 - 44 - self.stack.spacing - self.previewTop.constant - 10;
    CGFloat canvasWidth = width - self.stackLeading.constant + self.stackTrailing.constant - 24;
    if (wide) canvasWidth -= self.inspectorWidth.constant + self.editorWorkspace.spacing;
    CGFloat height = floor(MIN(MAX(120, available), MAX(0, canvasWidth) / self.canvasAspect.multiplier));
    if (height > 0 && self.previewHeight.constant != height) self.previewHeight.constant = height;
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
    [self syncShapeButtons];
}

- (void)toggleMenu {
    if (self.canvasFullscreen) [self toggleCanvas];
    self.touchSettings.hidden = !self.touchSettings.hidden;
    [self.view layoutIfNeeded];
    [self.scroll setContentOffset:CGPointMake(0, -self.scroll.adjustedContentInset.top) animated:NO];
}

- (void)sizePresetChanged:(UISegmentedControl *)control {
    CGFloat sizes[3] = {0.85, 1.0, 1.15};
    self.sizeSlider.value = sizes[control.selectedSegmentIndex];
    [self sizeChanged:self.sizeSlider];
}

- (void)sizeChanged:(UISlider *)slider {
    self.sizeValue.text = [NSString stringWithFormat:@"%.2fx", slider.value];
    NCLRKeymap.shared.buttonSize = slider.value;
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
    NSString *key = screen == 1 ? NCLRInventoryEscape : screen == 2 ? NCLRPauseEscape : @"jump";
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
    self.keyXSlider.value = NCLRKeypadMirrored(self.selectedKey) ? 1 - [position[@"x"] doubleValue] : [position[@"x"] doubleValue];
    self.keyYSlider.value = [position[@"y"] doubleValue];
    self.keyCoordinates.text = [NSString stringWithFormat:@"X %.1f%%   Y %.1f%%",
        100 * self.keyXSlider.value, 100 * self.keyYSlider.value];
}

- (void)keyCoordinateChanged:(UISlider *)sender {
    if (!self.selectedKey.length) return;
    NSMutableDictionary *position = [NCLRKeymap.shared.positions[self.selectedKey] mutableCopy];
    if (!position) return;
    NSDictionary *before = sender.isTracking ? nil : [self keyLayoutSnapshot];
    if (sender == self.keyXSlider) position[@"x"] = @(NCLRKeypadMirrored(self.selectedKey) ? 1 - sender.value : sender.value);
    else position[@"y"] = @(sender.value);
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
    [self layoutMenuPairButtons];
    self.zonePreview.hidden = YES;
    NCLRKeymap *map = NCLRKeymap.shared;
    for (NSString *key in self.previewButtons) {
        NCLRKeycapButton *button = (NCLRKeycapButton *)self.previewButtons[key];
        BOOL hidden = [map isHidden:key];
        button.hidden = ![self showsKeyOnCanvas:key] || [map.deletedKeys containsObject:key] || !map.positions[key] ||
                        (hidden && ![key isEqual:self.selectedKey]);
        if (button.hidden) continue;
        button.frame = NCLRKeypadBounds(key, self.preview.bounds.size);
        button.viewportHeight = self.preview.bounds.size.height;
        button.accessibilityLabel = NCLRKeypadTitle(key);
        button.accessibilityValue = hidden ? @"游戏中隐藏" : NCLRKeypadCaption(key);
        [button setNeedsDisplay];
        if ([key isEqual:@"move"] && [key isEqual:self.selectedKey] && !hidden &&
            !self.zoneEditor.hidden && map.joystickSafeZone) {
            [CATransaction begin];
            [CATransaction setDisableActions:YES];
            self.zonePreview.frame = self.preview.bounds;
            self.zonePreview.path = [NCLRJoystickZoneEditor outline:button.frame scale:map.joystickSafeScale].CGPath;
            self.zonePreview.hidden = NO;
            [CATransaction commit];
        }
    }
    [self.keySample setNeedsDisplay];
    [self updateSelection];
}

- (void)playPreview {
    NCLRKeyCanvas *canvas = [[NCLRKeyCanvas alloc] init];
    canvas.contentMode = UIViewContentModeRedraw;
    canvas.backdrop = self.preview.backdrop ?: 1;
    canvas.clipsToBounds = YES;
    NCLRKeymap *map = NCLRKeymap.shared;
    NSMutableArray *keys = [NSMutableArray array];
    for (NSString *key in self.previewButtons) {
        if (![self showsKeyOnCanvas:key] || !map.positions[key] || [map isHidden:key] ||
            [map.deletedKeys containsObject:key] || [map opacityForKey:key] <= 0) continue;
        [keys addObject:key];
    }
    if (self.layoutScreenControl.selectedSegmentIndex != 0 && [map showsMenuPointer]) {
        [keys addObjectsFromArray:@[@"pointer.L", @"pointer.R"]];
    }
    for (NSString *key in keys) {
        NCLRKeycapButton *button = [[NCLRKeycapButton alloc] initWithFrame:CGRectZero];
        button.accessibilityIdentifier = key;
        button.accessibilityLabel = NCLRKeypadTitle(key);
        [canvas addSubview:button];
    }
    __weak NCLRKeyCanvas *weakCanvas = canvas;
    canvas.layoutKeys = ^{
        NCLRKeyCanvas *view = weakCanvas;
        for (NCLRKeycapButton *button in view.subviews) {
            NSString *key = button.accessibilityIdentifier;
            button.viewportHeight = view.bounds.size.height;
            button.frame = [key hasPrefix:@"pointer."] ? NCLRMenuPairRect(view, @"keypad", [key hasSuffix:@"R"])
                                                       : NCLRKeypadBounds(key, view.bounds.size);
            [button setNeedsDisplay];
        }
    };
    [canvas presentFrom:self];
}

- (void)pickKeyArt {
    if (self.selectedKey.length == 0) return;
    NSString *existing = [NCLRKeymap.shared artForKey:self.selectedKey];
    if (existing.length > 0) {
        UIAlertController *sheet = [UIAlertController alertControllerWithTitle:@"按钮图片"
            message:nil preferredStyle:UIAlertControllerStyleActionSheet];
        [sheet addAction:[UIAlertAction actionWithTitle:@"更换图片" style:UIAlertActionStyleDefault
            handler:^(UIAlertAction *action) { [self chooseKeyArtImage]; }]];
        [sheet addAction:[UIAlertAction actionWithTitle:@"清除图片" style:UIAlertActionStyleDestructive
            handler:^(UIAlertAction *action) {
                [NCLRKeymap.shared setArt:nil forKey:self.selectedKey];
                [self refreshPreviewButtons];
                [self selectKey:self.selectedKey];
            }]];
        [sheet addAction:[UIAlertAction actionWithTitle:@"取消" style:UIAlertActionStyleCancel handler:nil]];
        sheet.popoverPresentationController.sourceView = self.keyArtButton;
        [self presentViewController:sheet animated:YES completion:nil];
        return;
    }
    [self chooseKeyArtImage];
}

- (void)chooseKeyArtImage {
    self.pickingArtForKey = self.selectedKey;
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initForOpeningContentTypes:@[UTTypePNG] asCopy:YES];
    picker.delegate = self;
    [self presentViewController:picker animated:YES completion:nil];
}

- (void)keyLabelChanged:(UITextField *)sender {
    NSString *key = self.selectedKey;
    if (key.length == 0) return;
    [NCLRKeymap.shared setCanvasLabel:sender.text forKey:key];
    [self refreshPreviewButtons];
    self.keyEditTitle.text = NCLRKeypadTitle(key);
}

- (void)selectKey:(NSString *)key {
    BOOL menuCanvasKey = [NCLRKeymap.shared isMenuCanvasKey:key];
    if (key && ([NCLRKeymap.shared.deletedKeys containsObject:key] ||
                (!NCLRKeymap.shared.bindings[key] && !menuCanvasKey))) key = nil;
    self.selectedKey = key;
    self.zoneEditor.hidden = ![key isEqual:@"move"] || self.modeControl.selectedSegmentIndex >= 2;
    [self.zoneEditor configureEnabled:NCLRKeymap.shared.joystickSafeZone scale:NCLRKeymap.shared.joystickSafeScale];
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
    self.keyVisibleSwitch.enabled = key.length > 0 && !NCLRIsMenuKey(key) && !menuCanvasKey && ![key isEqual:@"keyboard"];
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
    CGFloat keyOpacity = key.length > 0 ? [NCLRKeymap.shared opacityForKey:key] : 1.0;
    self.keyOpacitySlider.enabled = key.length > 0;
    self.keyOpacitySlider.value = keyOpacity;
    self.keyOpacityValue.text = [NSString stringWithFormat:@"%.0f%%", keyOpacity * 100.0];
    self.keyOpacitySlider.accessibilityValue = self.keyOpacityValue.text;
    NSString *art = key.length ? [NCLRKeymap.shared artForKey:key] : nil;
    [self.keyArtButton setTitle:(art.length > 0 ? @"更换图片 / 清除" : @"选择图片")
                       forState:UIControlStateNormal];
    self.keyArtButton.enabled = key.length > 0 && !NCLRIsMenuKey(key) && !menuCanvasKey &&
        ![key isEqualToString:@"move"];
    self.keyLabelField.text = key.length ? (NCLRKeymap.shared.labels[key] ?: @"") : @"";
    self.keyLabelField.enabled = key.length > 0 && !NCLRIsMenuKey(key) && !menuCanvasKey &&
        ![key isEqualToString:@"move"];
    self.keyEditTitle.text = NCLRKeypadTitle(key);
    self.keySample.accessibilityIdentifier = key;
    self.keySample.hidden = !key.length;
    [self.keySample setNeedsDisplay];
    [self updateCoordinateReadout];
    [self updateCanvasTools];
    [self.preview setNeedsLayout];
}

- (NSDictionary *)keyLayoutSnapshot {
    NCLRKeymap *keymap = NCLRKeymap.shared;
    return @{@"positions": [keymap.positions copy], @"hidden": [keymap.hiddenKeys copy],
             @"bindings": [keymap.bindings copy], @"deletedKeys": [keymap.deletedKeys copy],
             @"combinations": [keymap.combinations copy] ?: @{}, @"labels": [keymap.labels copy] ?: @{},
             @"buttonStyle": @(keymap.buttonStyle),
             @"keyOpacities": [keymap.keyOpacities copy] ?: @{},
             @"joystickSafeZone": @(keymap.joystickSafeZone),
             @"joystickSafeScale": @(keymap.joystickSafeScale),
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
    keys.buttonStyle = [snapshot[@"buttonStyle"] integerValue];
    keys.joystickSafeZone = [snapshot[@"joystickSafeZone"] boolValue];
    keys.joystickSafeScale = [snapshot[@"joystickSafeScale"] doubleValue];
    keys.positions = [snapshot[@"positions"] mutableCopy];
    keys.hiddenKeys = [snapshot[@"hidden"] mutableCopy];
    keys.bindings = [snapshot[@"bindings"] mutableCopy];
    keys.combinations = [snapshot[@"combinations"] mutableCopy] ?: [NSMutableDictionary dictionary];
    keys.labels = [snapshot[@"labels"] mutableCopy] ?: [NSMutableDictionary dictionary];
    keys.keyOpacities = [snapshot[@"keyOpacities"] mutableCopy] ?: [NSMutableDictionary dictionary];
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

- (void)keyOpacityChanged:(UISlider *)sender {
    if (self.selectedKey.length == 0) return;
    NSDictionary *before = sender.isTracking ? nil : [self keyLayoutSnapshot];
    [NCLRKeymap.shared setOpacity:sender.value forKey:self.selectedKey];
    self.keyOpacityValue.text = [NSString stringWithFormat:@"%.0f%%", sender.value * 100.0];
    sender.accessibilityValue = self.keyOpacityValue.text;
    [self.previewButtons[self.selectedKey] setNeedsDisplay];
    [self.keySample setNeedsDisplay];
    if (before) {
        [self pushUndo:before];
        [NCLRKeymap.shared save];
    }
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
    ((NCLRKeyCanvas *)self.preview).selectedButton = self.selectedKey.length ? self.previewButtons[self.selectedKey] : nil;
    if (self.selectedKey.length == 0) {
        self.selection.hidden = YES;
        self.resizeHandle.hidden = YES;
        return;
    }
    UIButton *button = self.previewButtons[self.selectedKey];
    if (!button || button.hidden) {
        self.selection.hidden = self.resizeHandle.hidden = YES;
        return;
    }
    BOOL move = [self.selectedKey isEqual:@"move"];
    BOOL square = move ? [NCLRKeymap.shared.touchMode isEqual:@"dpad"] :
        NCLRKeymap.shared.buttonStyle == 1 || NCLRKeypadArt(self.selectedKey) != nil;
    CGRect frame = CGRectInset(NCLRKeyFace(button.frame, square), -3, -3);
    self.selection.frame = frame;
    self.selection.layer.cornerRadius = square ? MIN(7, frame.size.height * 0.18) : frame.size.height * 0.5;
    self.selection.hidden = NO;
    CGFloat offset = square ? 1 : 0.7071;
    self.resizeHandle.center = CGPointMake(CGRectGetMidX(frame) + offset * frame.size.width * 0.5,
                                           CGRectGetMidY(frame) + offset * frame.size.height * 0.5);
    self.resizeHandle.hidden = NO;
}

- (void)tapKey:(UITapGestureRecognizer *)sender {
    UIButton *button = (UIButton *)sender.view;
    [self selectKey:button.accessibilityIdentifier];
}

- (UIButton *)menuPairCanvasButton:(NSString *)title {
    NCLRKeycapButton *button = [[NCLRKeycapButton alloc] initWithFrame:CGRectZero];
    button.accessibilityIdentifier = [@"pointer." stringByAppendingString:title];
    button.accessibilityLabel = [@"菜单" stringByAppendingString:title];
    [button addGestureRecognizer:[[UIPanGestureRecognizer alloc] initWithTarget:self action:@selector(dragMenuPair:)]];
    return button;
}

- (void)layoutMenuPairButtons {
    NSArray *buttons = @[self.menuLeftCanvasButton, self.menuRightCanvasButton];
    for (NSInteger index = 0; index < 2; index++) {
        NCLRKeycapButton *button = buttons[index];
        button.hidden = self.layoutScreenControl.selectedSegmentIndex == 0;
        button.viewportHeight = self.preview.bounds.size.height;
        button.frame = NCLRMenuPairRect(self.preview, @"keypad", index);
        [button setNeedsDisplay];
    }
}

- (void)dragMenuPair:(UIPanGestureRecognizer *)sender {
    UIButton *button = (UIButton *)sender.view;
    if (button == nil) return;
    CGRect area = [self previewContentRect];
    if (CGRectIsEmpty(area)) return;
    CGPoint point = [sender locationInView:self.preview];
    CGFloat x = MAX(0.05, MIN(0.95, (point.x - area.origin.x) / area.size.width));
    CGFloat y = MAX(0.05, MIN(0.95, (point.y - area.origin.y) / area.size.height));
    NSInteger index = button == self.menuLeftCanvasButton ? 0 : 1;
    // The button follows the finger at once; the file is written when it lands.
    button.center = CGPointMake(point.x, point.y);
    if (sender.state == UIGestureRecognizerStateEnded ||
        sender.state == UIGestureRecognizerStateCancelled) {
        [NCLRKeymap.shared setMenuButtonCentre:CGPointMake(x, y)
                                          index:index
                                     controller:@"keypad"];
        [self layoutMenuPairButtons];
        [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleLight] impactOccurred];
    }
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
        self.dragStartCenter = button.center;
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
        UIButton *target = self.previewButtons[other];
        if (!target || target.hidden || [other isEqual:key] || [NCLRKeymap.shared isHidden:other]) continue;
        CGFloat ox = target.center.x / area.size.width, oy = target.center.y / area.size.height;
        if (fabs(x - ox) < 0.018) x = ox;
        if (fabs(y - oy) < 0.018) y = oy;
    }
    NSDictionary *old = NCLRKeymap.shared.positions[key];
    NCLRKeymap.shared.positions[key] = @{
        @"x" : @(NCLRKeypadMirrored(key) ? 1 - x : x),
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
    NSDictionary *old = self.gestureStartPositions[@"positions"][self.selectedKey];
    if (!old) return;
    CGFloat oldHeight = [old[@"size"] doubleValue];
    CGFloat oldWidth = NCLRKeyWidthForPosition(old, self.selectedKey);
    BOOL menu = NCLRIsMenuKey(self.selectedKey) || [NCLRKeymap.shared isMenuCanvasKey:self.selectedKey];
    CGFloat unit = self.preview.bounds.size.height * (menu ? 1 : NCLRKeymap.shared.buttonSize);
    CGPoint translation = [sender translationInView:self.preview];
    CGFloat delta = (translation.x + translation.y) / MAX(1, unit);
    CGFloat ratio = 1 + delta / MIN(oldWidth, oldHeight);
    ratio = MAX(0.045 / MIN(oldWidth, oldHeight), MIN(MIN(1 / oldWidth, 0.45 / oldHeight), ratio));
    CGFloat width = oldWidth * ratio, height = oldHeight * ratio;
    NCLRKeymap.shared.positions[self.selectedKey] = @{
        @"x" : old[@"x"], @"y" : old[@"y"], @"size" : @(height), @"width" : @(width),
    };
    self.keyWidthSlider.value = width;
    self.keySizeSlider.value = height;
    self.keyWidthValue.text = [NSString stringWithFormat:@"%.2f", width];
    self.keySizeValue.text = [NSString stringWithFormat:@"%.2f", height];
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

- (void)deadzoneChanged:(UISlider *)slider {
    NCLRKeymap.shared.joystickDeadzone = slider.value;
    self.deadzoneValue.text = [NSString stringWithFormat:@"%.0f%%", slider.value * 100.0];
}

- (void)sprintButtonChanged:(UISwitch *)sender {
    NCLRKeymap.shared.sprintButton = sender.on;
}

- (void)leftHandedChanged:(UISwitch *)sender {
    NCLRKeymap.shared.leftHanded = sender.on;
    [self updateCoordinateReadout];
    [self.preview setNeedsLayout];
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
    [self.preview setNeedsLayout];
}

- (void)styleChanged:(UIButton *)control {
    if (NCLRKeymap.shared.buttonStyle == control.tag) return;
    NSDictionary *before = [self keyLayoutSnapshot];
    NCLRKeymap.shared.buttonStyle = control.tag;
    [self pushUndo:before];
    [NCLRKeymap.shared save];
    [self syncShapeButtons];
    [self.preview setNeedsLayout];
}

- (void)menuPairSizeChanged:(UISlider *)sender {
    [NCLRKeymap.shared setMenuButtonScale:sender.value controller:@"keypad"];
    self.menuPairSizeValue.text = [NSString stringWithFormat:@"%.2fx", sender.value];
    sender.accessibilityValue = self.menuPairSizeValue.text;
    [self layoutMenuPairButtons];
}

- (void)presetChanged:(UISegmentedControl *)control {
    NSArray<NSString *> *presets = @[@"fcl", @"classic", @"minimal"];
    NSInteger index = MAX(0, MIN((NSInteger)presets.count - 1, control.selectedSegmentIndex));
    [NCLRKeymap.shared applyPreset:presets[index]];
    [NCLRKeymap.shared save];
    [self refreshPreviewButtons];
    [self selectKey:NCLRKeymap.shared.positions[self.selectedKey ?: @""] ? self.selectedKey : @"jump"];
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
    NSString *artKey = self.pickingArtForKey;
    self.pickingArtForKey = nil;
    if (artKey.length > 0) {
        BOOL scoped = [url startAccessingSecurityScopedResource];
        NSData *png = NCLRReadMouseCursorPNG(url);
        if (scoped) [url stopAccessingSecurityScopedResource];
        if (png == nil) {
            UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"无法导入图片"
                message:@"请选择宽高各不超过 256 像素、文件不超过 2 MB 的 PNG。"
                preferredStyle:UIAlertControllerStyleAlert];
            [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
            [self presentViewController:alert animated:YES completion:nil];
            return;
        }
        NSString *folder = [NCLRInstanceConfigHome() stringByAppendingPathComponent:@"touchpad-backgrounds"];
        [NSFileManager.defaultManager createDirectoryAtPath:folder withIntermediateDirectories:YES
                                                 attributes:nil error:nil];
        NSString *name = [NSString stringWithFormat:@"keypad-%@.png", NSUUID.UUID.UUIDString.lowercaseString];
        NSURL *destination = [NSURL fileURLWithPath:[folder stringByAppendingPathComponent:name]];
        NSError *error = nil;
        if ([png writeToURL:destination options:NSDataWritingAtomic error:&error]) {
            [NCLRKeymap.shared setArt:name forKey:artKey];
            [self refreshPreviewButtons];
            [self selectKey:artKey];
            return;
        }
        UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"无法保存图片"
            message:error.localizedDescription preferredStyle:UIAlertControllerStyleAlert];
        [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
        [self presentViewController:alert animated:YES completion:nil];
        return;
    }
    BOOL scoped = [url startAccessingSecurityScopedResource];
    NSError *error = nil;
    NSData *data = [NSData dataWithContentsOfURL:url options:0 error:&error];
    if (scoped) [url stopAccessingSecurityScopedResource];
    BOOL valid = NCLRKeypadConfiguration(data) != nil;
    BOOL ok = valid && [data writeToFile:NCLRKeymap.shared.path options:NSDataWritingAtomic error:&error];
    if (ok) {
        [NCLRKeymap.shared load];
        NCLRKeymap *map = NCLRKeymap.shared;
        [self.undoStack removeAllObjects];
        [self.redoStack removeAllObjects];
        self.leftHandedSwitch.on = map.leftHanded;
        self.dynamicSwitch.on = map.dynamicJoystick;
        self.joystickSprintSwitch.on = map.joystickSprint;
        self.sprintButtonSwitch.on = map.sprintButton;
        self.iconLabelsSwitch.on = map.iconLabels;
        self.modeControl.selectedSegmentIndex = [map.touchMode isEqual:@"dpad"] ? (map.splitControls ? 3 : 2)
                                              : ([map.touchMode isEqual:@"tap"] ? 1 : 0);
        self.sensitivitySlider.value = map.sensitivity;
        self.deadzoneSlider.value = map.joystickDeadzone;
        self.sizeSlider.value = map.buttonSize;
        self.menuPairSizeSlider.value = [map menuButtonScaleForController:@"keypad"];
        self.menuPairSizeValue.text = [NSString stringWithFormat:@"%.2fx", self.menuPairSizeSlider.value];
        [self sizeChanged:self.sizeSlider];
        [self sensitivityChanged:self.sensitivitySlider];
        [self deadzoneChanged:self.deadzoneSlider];
        [self refreshPreviewButtons];
        [self layoutScreenChanged];
    }
    NSString *message = ok ? @"已更新当前布局。"
                           : (error.localizedDescription ?: @"请选择 keypad 布局 JSON。");
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:ok ? @"导入成功" : @"导入失败"
                                                                   message:message
                                                            preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)modeChanged:(UISegmentedControl *)control {
    NCLRKeymap.shared.touchMode = @[@"crosshair", @"tap", @"dpad", @"dpad"][control.selectedSegmentIndex];
    NCLRKeymap.shared.splitControls = control.selectedSegmentIndex == 3;
    self.zoneEditor.hidden = ![self.selectedKey isEqual:@"move"] || control.selectedSegmentIndex >= 2;
    [self.preview setNeedsLayout];
}

- (void)dynamicChanged:(UISwitch *)sender {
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
    self.layoutScreenControl.selectedSegmentIndex = 0;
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
    NCLRTouchpadKeyPickerController *picker = [self keypadKeyPickerWithTitle:@"添加触控键"];
    picker.onPick = ^(NSArray<NSString *> *keys, BOOL combination) {
        NSString *picked = keys.firstObject;
        if (picked.length == 0) return;
        BOOL keyboard = NCLRIsKeyboardKey(picked);
        NSString *keyId = keyboard ? @"keyboard" : picked;
        NSString *label = keyboard ? @"系统键盘" : picked;
        if (combination && keys.count > 1 && !keyboard) {
            // A combination keeps its first key as the binding (that is what the
            // engine's key table is asked about) and stores the rest beside it.
            label = [keys componentsJoinedByString:@"+"];
        }
        NSDictionary *before = [self keyLayoutSnapshot];
        NSInteger screen = self.layoutScreenControl.selectedSegmentIndex;
        NSString *selected = keyId;
        if (screen == 1 || screen == 2) {
            selected = [NCLRKeymap.shared addMenuKey:keyId label:label screen:screen];
        } else {
            // The layout id, first binding and display caption are independent.
            // Older files may already use the first key as a chord's id.
            if (!keyboard && ((combination && keys.count > 1) || NCLRKeymap.shared.combinations[keyId].count)) {
                selected = [@"custom." stringByAppendingString:NSUUID.UUID.UUIDString.lowercaseString];
            }
            [NCLRKeymap.shared addKey:selected label:keyboard ? label : picked];
        }
        if (combination && keys.count > 1 && !keyboard) {
            [NCLRKeymap.shared setCombination:keys forKey:selected];
            [NCLRKeymap.shared setCanvasLabel:label forKey:selected];
        }
        [self pushUndo:before];
        [NCLRKeymap.shared save];
        [self refreshPreviewButtons];
        [self selectKey:selected];
    };
    [self presentViewController:picker animated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
}

/// The shared keyboard picker. Every key it shows is one the engine resolves
/// (`launcher_input`), so nothing is hidden and nothing can be added that the
/// game would ignore. Custom buttons can also store a chord.
- (NCLRTouchpadKeyPickerController *)keypadKeyPickerWithTitle:(NSString *)title {
    NCLRTouchpadKeyPickerController *picker = [[NCLRTouchpadKeyPickerController alloc] init];
    picker.pickerTitle = title;
    picker.allowsCombination = YES;
    picker.accentColor = NCLRAccent();
    picker.palette = NCLRLauncherPalette();
    picker.modalPresentationStyle = UIModalPresentationFullScreen;
    return picker;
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
    NCLRTouchpadKeyPickerController *picker = [self keypadKeyPickerWithTitle:names[sender.tag]];
    picker.currentKey = NCLRKeymap.shared.bindings[key];
    picker.onPick = ^(NSArray<NSString *> *picked, BOOL combination) {
        NSString *binding = picked.firstObject;
        if (binding.length == 0) return;
        NCLRKeymap.shared.bindings[key] = binding;
        [weakSender setTitle:binding forState:UIControlStateNormal];
    };
    [self presentViewController:picker animated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
}
- (BOOL)prefersStatusBarHidden {
    return YES;
}

- (BOOL)prefersHomeIndicatorAutoHidden {
    return YES;
}
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures {
    return UIRectEdgeBottom;
}

- (CGRect)previewContentRect {
    return self.preview.bounds;
}

- (void)toggleCanvas {
    self.canvasFullscreen = !self.canvasFullscreen;
    self.touchSettings.hidden = YES;
    if (self.canvasFullscreen) {
        self.inspectorWidth.active = NO;
        self.stackedInspectorHeight.active = NO;
    }
    self.editorInspector.hidden = self.canvasFullscreen;
    self.sceneBar.hidden = self.canvasFullscreen;
    self.previewTop.constant = self.canvasFullscreen ? 8 : 48;
    [self.view setNeedsLayout];
    NSString *symbol = self.canvasFullscreen ? @"arrow.down.right.and.arrow.up.left" : @"arrow.up.left.and.arrow.down.right";
    [self.canvasClose setImage:[UIImage systemImageNamed:symbol] forState:UIControlStateNormal];
    self.canvasClose.accessibilityLabel = self.canvasFullscreen ? @"退出全屏" : @"全屏编辑";
    [self.preview setNeedsLayout];
    self.scroll.scrollEnabled = !self.canvasFullscreen;
    if (self.canvasFullscreen) [self.scroll setContentOffset:CGPointZero animated:NO];
    self.previewCard.layer.cornerRadius = self.canvasFullscreen ? 0 : 18;
    self.preview.layer.cornerRadius = self.canvasFullscreen ? 0 : 12;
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
    NSInteger mode = MAX(0, MIN(3, self.modeControl.selectedSegmentIndex));
    NCLRKeymap.shared.touchMode = @[@"crosshair", @"tap", @"dpad", @"dpad"][mode];
    NCLRKeymap.shared.splitControls = mode == 3;
    NCLRKeymap.shared.dynamicJoystick = self.dynamicSwitch.on;
    NCLRKeymap.shared.leftHanded = self.leftHandedSwitch.on;
    NCLRKeymap.shared.joystickSprint = self.joystickSprintSwitch.on;
    NCLRKeymap.shared.sensitivity = self.sensitivitySlider.value;
    NCLRKeymap.shared.joystickDeadzone = self.deadzoneSlider.value;
    NCLRKeymap.shared.sprintButton = self.sprintButtonSwitch.on;
    NCLRKeymap.shared.iconLabels = self.iconLabelsSwitch.on;
    NSError *error = nil;
    BOOL saved = [NCLRKeymap.shared saveWithError:&error];
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:saved ? @"已保存" : @"无法保存按键布局"
                                        message:saved ? nil : (error.localizedDescription ?: @"请检查存储空间后重试。")
                                 preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
    [self presentViewController:alert animated:YES completion:nil];
}

- (void)exitKeymap {
    [self dismissViewControllerAnimated:YES completion:nil];
}
@end

@interface NCLRKeypadPreview : NCLRLayoutCanvas
@end

@implementation NCLRKeypadPreview
- (void)drawRect:(CGRect)rect {
    [super drawRect:rect];
    NCLRKeymap *map = NCLRKeymap.shared;
    for (NSString *key in map.bindings) {
        if (NCLRKeypadDirection(key) || NCLRIsMenuKey(key) || [map isMenuCanvasKey:key] ||
            [map isHidden:key] || [map.deletedKeys containsObject:key]) continue;
        NCLRDrawKeycap(key, NCLRKeypadBounds(key, self.bounds.size), self.bounds.size.height, NO, NO);
    }
}
@end

@interface NCLRTouchPageController : NCLRPageController
@property (nonatomic, copy) NSString *controllerName;
@property (nonatomic, strong) NCLRTouchpadProfile *touchpad;
@property (nonatomic, strong) UISegmentedControl *controllerControl;
@property (nonatomic, strong) UISegmentedControl *movementControl;
@property (nonatomic, strong) UISwitch *touchpadSprintSwitch;
@property (nonatomic, strong) UISegmentedControl *interactionControl;
@property (nonatomic, strong) NSMutableDictionary<NSString *, UISlider *> *touchpadOpacitySliders;
@property (nonatomic, strong) UISlider *touchSensitivitySlider;
@property (nonatomic, assign) CGFloat savedTouchSensitivity;
/// The opacity each scene had when it was last shown, so a failed save rolls
/// that scene back without touching the others.
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSNumber *> *savedSceneOpacities;
@property (nonatomic, strong) UISegmentedControl *previewSceneControl;
@property (nonatomic, strong) UIView *layoutPreview;
@property (nonatomic, strong) UISlider *accelerationSensitivitySlider;
@property (nonatomic, strong) UISlider *virtualMouseSpeedSlider;
@end

@implementation NCLRTouchPageController

- (void)viewDidLoad {
    [super viewDidLoad];
    self.controllerControl = [self selectorWithItems:@[@"touchpad（推荐）", @"keypad"]
        label:@"触控控制器" action:@selector(controllerChanged:)];
    self.controllerControl.apportionsSegmentWidthsByContent = YES;
    self.touchpadSprintSwitch = [[UISwitch alloc] init];
    self.touchpadSprintSwitch.accessibilityLabel = @"摇杆冲刺";
    self.touchpadSprintSwitch.accessibilityIdentifier = @"nclr.touch.joystickSprint";
    [self.touchpadSprintSwitch addTarget:self action:@selector(touchpadSprintChanged:)
                       forControlEvents:UIControlEventValueChanged];
    self.movementControl = [self selectorWithItems:@[@"摇杆", @"十字键"]
        label:@"移动方式" action:@selector(touchpadModeChanged:)];
    self.interactionControl = [self selectorWithItems:@[@"准心", @"触摸"]
        label:@"交互方式" action:@selector(touchpadModeChanged:)];
    self.previewSceneControl = [self selectorWithItems:NCLRTouchpadSceneTitles()
        label:@"预览场景" action:@selector(previewSceneChanged)];
    self.previewSceneControl.selectedSegmentIndex = 0;

    self.touchpadOpacitySliders = [NSMutableDictionary dictionary];
    NSMutableArray<NSDictionary *> *controls = [NSMutableArray array];
    NSArray<NSString *> *identifiers = NCLRTouchpadSceneIdentifiers();
    NSArray<NSString *> *titles = NCLRTouchpadSceneTitles();
    for (NSUInteger index = 0; index < identifiers.count; index++) {
        NSString *scene = identifiers[index];
        NSString *title = index < titles.count ? titles[index] : scene;
        UISlider *slider = [[UISlider alloc] init];
        slider.minimumValue = 0.15f;
        slider.maximumValue = 1.0f;
        slider.tag = (NSInteger)index;
        slider.accessibilityIdentifier = [NSString stringWithFormat:@"nclr.touchpad.opacity.%@", scene];
        slider.accessibilityLabel = [title stringByAppendingString:@"触控不透明度"];
        slider.minimumTrackTintColor = NCLRColor(.95, .95, .95, 1);
        [slider addTarget:self action:@selector(touchpadOpacityChanged:) forControlEvents:UIControlEventValueChanged];
        [slider addTarget:self action:@selector(commitTouchpadOpacity:)
         forControlEvents:UIControlEventTouchUpInside | UIControlEventTouchUpOutside];
        self.touchpadOpacitySliders[scene] = slider;
        [controls addObject:@{@"id": scene, @"title": title, @"slider": slider}];
    }

    self.touchSensitivitySlider = [[UISlider alloc] init];
    self.touchSensitivitySlider.minimumValue = 0.5f;
    self.touchSensitivitySlider.maximumValue = NCLRTouchpadMaximumSensitivity;
    self.touchSensitivitySlider.accessibilityLabel = @"触控视角灵敏度";
    self.touchSensitivitySlider.accessibilityIdentifier = @"nclr.touch.sensitivity";
    self.touchSensitivitySlider.minimumTrackTintColor = NCLRColor(.95, .95, .95, 1);
    [self.touchSensitivitySlider addTarget:self action:@selector(touchSensitivityChanged:)
                          forControlEvents:UIControlEventValueChanged];
    [self.touchSensitivitySlider addTarget:self action:@selector(commitTouchSensitivity:)
                          forControlEvents:UIControlEventTouchUpInside | UIControlEventTouchUpOutside];

    self.accelerationSensitivitySlider = [[UISlider alloc] init];
    self.accelerationSensitivitySlider.minimumValue = 0.0f;
    self.accelerationSensitivitySlider.maximumValue = 2.0f;
    self.accelerationSensitivitySlider.value = NCLRKeymapNumber(@"accelerationSensitivity", 0.0);
    self.accelerationSensitivitySlider.accessibilityLabel = @"加速度灵敏度";
    self.accelerationSensitivitySlider.accessibilityIdentifier = @"nclr.touch.accelerationSensitivity";
    self.accelerationSensitivitySlider.minimumTrackTintColor = NCLRColor(.95, .95, .95, 1);
    [self.accelerationSensitivitySlider addTarget:self action:@selector(accelerationSensitivityChanged:)
                                  forControlEvents:UIControlEventValueChanged];

    self.virtualMouseSpeedSlider = [[UISlider alloc] init];
    self.virtualMouseSpeedSlider.minimumValue = 0.5f;
    self.virtualMouseSpeedSlider.maximumValue = 10.0f;
    self.virtualMouseSpeedSlider.value = NCLRInputPreferences.shared.virtualMouseSpeed;
    self.virtualMouseSpeedSlider.accessibilityLabel = @"虚拟鼠标速度";
    self.virtualMouseSpeedSlider.accessibilityIdentifier = @"nclr.touch.virtualMouseSpeed";
    self.virtualMouseSpeedSlider.minimumTrackTintColor = NCLRColor(.95, .95, .95, 1);
    [self.virtualMouseSpeedSlider addTarget:self action:@selector(virtualMouseSpeedChanged:)
                           forControlEvents:UIControlEventValueChanged];

    // The card's last row: the player can switch the virtual mouse off and use
    // the screen directly, without leaving the launcher.
    UISwitch *virtualMouseSwitch = [[UISwitch alloc] init];
    virtualMouseSwitch.on = NCLRInputPreferences.shared.virtualMouse;
    virtualMouseSwitch.accessibilityLabel = @"虚拟鼠标";
    [virtualMouseSwitch addTarget:self action:@selector(virtualMouseChanged:)
                 forControlEvents:UIControlEventValueChanged];

    UISwitch *touchCursorSwitch = [[UISwitch alloc] init];
    touchCursorSwitch.on = NCLRInputPreferences.shared.showTouchCursor;
    touchCursorSwitch.accessibilityLabel = @"直接触控时显示指针";
    touchCursorSwitch.accessibilityIdentifier = @"nclr.touch.showTouchCursor";
    [touchCursorSwitch addTarget:self action:@selector(showTouchCursorChanged:)
                forControlEvents:UIControlEventValueChanged];

    __weak typeof(self) weakSelf = self;
    [self hostPage:@"touch" values:@{
        @"controller": self.controllerControl, @"movement": self.movementControl,
        @"joystickSprint": self.touchpadSprintSwitch,
        @"interaction": self.interactionControl, @"scene": self.previewSceneControl,
        @"sensitivity": self.touchSensitivitySlider, @"opacityControls": controls,
        @"accelerationSensitivity": self.accelerationSensitivitySlider,
        @"virtualMouse": virtualMouseSwitch,
        @"virtualMouseEnabled": @(virtualMouseSwitch.isOn),
        @"showTouchCursor": touchCursorSwitch,
        @"virtualMouseSpeed": self.virtualMouseSpeedSlider,
        @"virtualMouseSpeedValue": [NSString stringWithFormat:@"%.2f×", self.virtualMouseSpeedSlider.value],
        @"accelerationSensitivityValue": [NSString stringWithFormat:@"%.2f", self.accelerationSensitivitySlider.value],
    } action:^(NSString *action, NSDictionary *payload) {
        if ([action isEqual:@"edit"]) [weakSelf openLayoutEditor];
        if ([action isEqual:@"cursorLog"]) NCLRLog(@"cursor import: %@", payload[@"stage"]);
    }];
    [self loadController:NCLRActiveTouchController()];
}

- (void)virtualMouseChanged:(UISwitch *)sender {
    NCLRInputPreferences.shared.virtualMouse = sender.isOn;
    [self.pageContent updateValues:@{@"virtualMouseEnabled": @(sender.isOn)}];
    [NCLRInputPreferences.shared save];
    [NCLRVirtualMouse.shared refresh];
}

- (void)showTouchCursorChanged:(UISwitch *)sender {
    NCLRInputPreferences.shared.showTouchCursor = sender.isOn;
    [NCLRInputPreferences.shared save];
}

- (void)virtualMouseSpeedChanged:(UISlider *)sender {
    NCLRInputPreferences.shared.virtualMouseSpeed = sender.value;
    [NCLRInputPreferences.shared save];
    sender.accessibilityValue = [NSString stringWithFormat:@"%.2f×", sender.value];
    [self.pageContent updateValues:@{@"virtualMouseSpeedValue": sender.accessibilityValue}];
    [NCLRVirtualMouse.shared refresh];
}

- (void)accelerationSensitivityChanged:(UISlider *)sender {
    CGFloat value = round(sender.value * 100.0) / 100.0;
    NCLRKeymapSetValue(@"accelerationSensitivity", @(value));
    horizon_ios_set_touch_option(11, value);
    sender.accessibilityValue = [NSString stringWithFormat:@"%.2f", value];
    [self.pageContent updateValues:@{@"accelerationSensitivityValue": sender.accessibilityValue}];
}

- (void)viewWillAppear:(BOOL)animated {
    [super viewWillAppear:animated];
    if (self.controllerName) [self loadController:NCLRActiveTouchController()];
    self.accelerationSensitivitySlider.value = NCLRKeymapNumber(@"accelerationSensitivity", 0.0);
    self.accelerationSensitivitySlider.accessibilityValue = [NSString stringWithFormat:@"%.2f", self.accelerationSensitivitySlider.value];
    [self.pageContent updateValues:@{@"accelerationSensitivityValue": self.accelerationSensitivitySlider.accessibilityValue}];
}

- (UISegmentedControl *)selectorWithItems:(NSArray<NSString *> *)items label:(NSString *)label action:(SEL)action {
    UISegmentedControl *control = [[UISegmentedControl alloc] initWithItems:items];
    control.accessibilityLabel = label;
    [control addTarget:self action:action forControlEvents:UIControlEventValueChanged];
    return control;
}

- (void)loadController:(NSString *)name {
    if (self.touchpad && ![self saveTouchpadOpacity:NO]) return;
    if (![self saveTouchSensitivity:NO]) return;
    self.controllerName = name;
    BOOL isTouchpad = [name isEqualToString:@"touchpad"];
    if (isTouchpad) {
        self.touchpad = NCLRReadTouchpadProfile();
        CGFloat sharedSensitivity = NCLRKeymapNumber(@"sensitivity", self.touchpad.sensitivity);
        self.touchpad.sensitivity = MAX(0.5, MIN(NCLRTouchpadMaximumSensitivity, sharedSensitivity));
    } else {
        self.touchpad = nil;
        [NCLRKeymap.shared load];
    }
    self.controllerControl.selectedSegmentIndex = isTouchpad ? 0 : 1;
    [self syncTouchSensitivity];
    [self updatePreview];
}

- (void)syncTouchpadOpacity {
    if (!self.savedSceneOpacities) self.savedSceneOpacities = [NSMutableDictionary dictionary];
    for (NSString *scene in NCLRTouchpadSceneIdentifiers()) {
        CGFloat opacity = self.touchpad ? [self.touchpad opacityForScene:scene] : 1.0;
        self.savedSceneOpacities[scene] = @(opacity);
        UISlider *slider = self.touchpadOpacitySliders[scene];
        if (!slider) continue;
        slider.value = opacity;
        NSString *text = [NSString stringWithFormat:@"%.0f%%", opacity * 100.0];
        slider.accessibilityValue = text;
        [self.pageContent updateValues:@{scene: text}];
    }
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
    [self.pageContent updateValues:@{@"sensitivityValue": self.touchSensitivitySlider.accessibilityValue}];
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
    NCLRKeymap.shared.sensitivity = sensitivity;
    NCLRKeymapSetValue(@"sensitivity", @(sensitivity));
    horizon_ios_set_touch_option(4, sensitivity);
    sender.accessibilityValue = [NSString stringWithFormat:@"%.0f%%", sensitivity * 100.0];
    [self.pageContent updateValues:@{@"sensitivityValue": sender.accessibilityValue}];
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
        if (!saved) [NCLRKeymap.shared load];
    }
    if (!saved) {
        NCLRKeymap.shared.sensitivity = self.savedTouchSensitivity;
        NCLRKeymapSetValue(@"sensitivity", @(self.savedTouchSensitivity));
        horizon_ios_set_touch_option(4, self.savedTouchSensitivity);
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
    [self.pageContent updateValues:@{scene: text}];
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
    UIView *preview;
    if (self.touchpad) {
        self.touchpadSprintSwitch.on = self.touchpad.joystickSprint;
        self.movementControl.selectedSegmentIndex = [self.touchpad.movement isEqualToString:@"joystick"] ? 0 : 1;
        self.interactionControl.selectedSegmentIndex = [self.touchpad.interaction isEqualToString:@"crosshair"] ? 0 : 1;
        [self syncTouchpadOpacity];
        preview = NCLRTouchpadPreview(self.touchpad, self.previewSceneControl.selectedSegmentIndex);
    } else {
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
    self.layoutPreview = preview;
    [self.pageContent updateValues:@{@"preview": preview, @"touchpad": @(self.touchpad != nil),
                                     @"previewAspect": @(self.touchpad ? 16.0 / 9.0 : NCLRGameViewportAspect(self.view)),
                                     @"touchpadJoystick": @([self.touchpad.movement isEqualToString:@"joystick"])}];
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
    NSString *controllerPath = [NCLRInstanceConfigHome() stringByAppendingPathComponent:@"touch-controller.txt"];
    if (![next writeToFile:controllerPath atomically:YES encoding:NSUTF8StringEncoding error:&error]) {
        [self loadController:previous];
        [self showTouchError:error];
    }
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
        [self showTouchError:error];
    }
    [self updatePreview];
}

- (void)touchpadSprintChanged:(UISwitch *)sender {
    if (![self.touchpad.movement isEqualToString:@"joystick"]) return;
    BOOL previous = self.touchpad.joystickSprint;
    self.touchpad.joystickSprint = sender.isOn;
    NSError *error = nil;
    if (![self.touchpad saveWithError:&error]) {
        self.touchpad.joystickSprint = previous;
        [self showTouchError:error];
    }
    [self updatePreview];
}

- (void)openLayoutEditor {
    UIViewController *editor = self.touchpad
        ? [[NCLRTouchpadEditorController alloc] initWithProfile:self.touchpad palette:NCLRLauncherPalette()]
        : [[NCLRKeymapController alloc] init];
    editor.view.tintColor = NCLRAccent();
    editor.modalPresentationStyle = UIModalPresentationFullScreen;
    [self presentViewController:editor animated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
}
@end

#pragma mark - Root

typedef void (^NCLRResourceReport)(NSString *line, float progress);

static NSString *NCLRDownloadByteCount(unsigned long long bytes) {
    return bytes ? [NSByteCountFormatter stringFromByteCount:bytes countStyle:NSByteCountFormatterCountStyleFile] : @"0 B";
}

static BOOL NCLRValidResourceMetadata(id metadata) {
    if (![metadata isKindOfClass:NSDictionary.class]) return NO;
    NSString *address = NCLRString(metadata[@"url"]);
    NSURL *url = address.length ? [NSURL URLWithString:address] : nil;
    NSNumber *size = metadata[@"size"];
    return [url.scheme.lowercaseString isEqualToString:@"https"] && url.host.length &&
           NCLRIsResourceSHA1(NCLRString(metadata[@"sha1"])) &&
           [size isKindOfClass:NSNumber.class] && size.longLongValue > 0 &&
           size.unsignedLongLongValue <= UINT32_MAX;
}

static NSDictionary *NCLRParseResourceVersion(NSData *data) {
    id version = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    if (![version isKindOfClass:NSDictionary.class] || ![NCLRString(version[@"id"]) isEqualToString:@"26.3"]) return nil;
    id downloads = version[@"downloads"];
    if (![downloads isKindOfClass:NSDictionary.class] || !NCLRValidResourceMetadata(downloads[@"client"]) ||
        !NCLRValidResourceMetadata(version[@"assetIndex"])) return nil;
    return version;
}

static NSString *NCLRResourceObjectPath(NSString *objects, NSString *hash) {
    return [[objects stringByAppendingPathComponent:[hash substringToIndex:2]] stringByAppendingPathComponent:hash];
}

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
    self.cancelRequested = YES;
    [self.downloader invalidate];
}

- (NSDictionary *)resourceVersionInCache:(NSString *)cache
                                  report:(NCLRResourceReport)report error:(NSString **)error {
    NSString *path = [cache stringByAppendingPathComponent:@"version-26.3.plist"];
    NSDictionary *record = [NSDictionary dictionaryWithContentsOfFile:path];
    NSData *bytes = [record[@"bytes"] isKindOfClass:NSData.class] ? record[@"bytes"] : nil;
    NSString *sha1 = NCLRString(record[@"sha1"]);
    NSDictionary *cached = NCLRIsResourceSHA1(sha1) && NCLRResourceDataMatches(bytes, sha1, nil)
        ? NCLRParseResourceVersion(bytes) : nil;
    NSDate *modified = [[[NSFileManager defaultManager] attributesOfItemAtPath:path error:nil] fileModificationDate];
    NSTimeInterval age = -modified.timeIntervalSinceNow;
    if (cached && modified && age >= 0 && age < 6 * 60 * 60) return cached;

    report(@"读取 Mojang 版本清单…", 0.01);
    NSURL *manifestURL = [NSURL URLWithString:@"https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"];
    NSError *problem = nil;
    NSData *manifestData = [self.downloader fetchResource:manifestURL toPath:nil sha1:nil size:nil
                                             preferMirror:NO usedMirror:NULL progress:nil error:&problem];
    id manifest = manifestData ? [NSJSONSerialization JSONObjectWithData:manifestData options:0 error:nil] : nil;
    id versions = [manifest isKindOfClass:NSDictionary.class] ? manifest[@"versions"] : nil;
    for (id entry in [versions isKindOfClass:NSArray.class] ? versions : @[]) {
        if (![entry isKindOfClass:NSDictionary.class] || ![NCLRString(entry[@"id"]) isEqualToString:@"26.3"]) continue;
        NSString *expected = NCLRString(entry[@"sha1"]);
        NSString *address = NCLRString(entry[@"url"]);
        if (!NCLRIsResourceSHA1(expected) || !address.length) break;
        report(@"读取 26.3 版本信息…", 0.02);
        NSData *versionData = [self.downloader fetchResource:[NSURL URLWithString:address] toPath:nil
                        sha1:expected size:nil preferMirror:NO usedMirror:NULL progress:nil error:&problem];
        NSDictionary *version = NCLRParseResourceVersion(versionData);
        if (version) {
            [@{@"sha1": expected, @"bytes": versionData} writeToFile:path atomically:YES];
            return version;
        }
        break;
    }

    if (cached && !self.cancelRequested) {
        NCLRLog(@"resource metadata: reused validated 26.3 cache (%@)", problem.localizedDescription ?: @"invalid version data");
        report(@"暂时无法刷新版本信息，使用已校验的缓存…", 0.02);
        return cached;
    }
    if (error) *error = problem.localizedDescription ?: @"Mojang 版本清单或 26.3 版本信息无效";
    return nil;
}

- (NSData *)prepareFile:(NSString *)path metadata:(NSDictionary *)metadata preferMirror:(BOOL)preferMirror
             startValue:(float)startValue endValue:(float)endValue
                 report:(NCLRResourceReport)report error:(NSString **)error {
    NSString *name = path.lastPathComponent;
    NSString *hash = metadata[@"sha1"];
    NSNumber *size = metadata[@"size"];
    report([NSString stringWithFormat:@"校验本地 %@…", name], startValue);
    NSData *cached = [NSData dataWithContentsOfFile:path options:NSDataReadingMappedIfSafe error:nil];
    if (NCLRResourceDataMatches(cached, hash, size)) return cached;

    __block NSTimeInterval lastReport = 0;
    __block NSTimeInterval lastChange = NSProcessInfo.processInfo.systemUptime;
    __block unsigned long long previousBytes = 0;
    __block NSString *previousHost = nil;
    BOOL usedMirror = NO;
    NSError *problem = nil;
    NSData *data = [self.downloader fetchResource:[NSURL URLWithString:metadata[@"url"]] toPath:path sha1:hash size:size
                                      preferMirror:preferMirror usedMirror:&usedMirror
                                          progress:^(unsigned long long bytes, NSString *host) {
        NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
        BOOL sourceChanged = ![previousHost isEqualToString:host];
        if (bytes != previousBytes || sourceChanged) lastChange = now;
        previousBytes = bytes;
        previousHost = host;
        if (!sourceChanged && now - lastReport < 0.25) return;
        lastReport = now;
        NSString *source = [host isEqualToString:@"bmclapi2.bangbang93.com"] ? @"BMCLAPI" : @"官方";
        NSString *line;
        if (bytes == size.unsignedLongLongValue) {
            line = [NSString stringWithFormat:@"校验并保存 %@…", name];
        } else if (now - lastChange >= 4.0) {
            line = [NSString stringWithFormat:@"等待 %@ 响应 · %@", source, name];
        } else {
            line = [NSString stringWithFormat:@"下载 %@ · %@ / %@ · %@", name, NCLRDownloadByteCount(bytes),
                    NCLRDownloadByteCount(size.unsignedLongLongValue), source];
        }
        double fraction = (double)bytes / size.unsignedLongLongValue;
        report(line, startValue + (endValue - startValue) * fraction);
    } error:&problem];
    if (data) NCLRLog(@"resource %@ downloaded from %@", name, usedMirror ? @"BMCLAPI" : @"Mojang");
    else if (error) *error = problem.localizedDescription;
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
    BOOL preferMirror = NCLRResourceMirrorEnabled();
    NSInteger concurrency = NCLRResourceDownloadConcurrency();
    self.progressValue = 0;
    self.lastLine = @"准备游戏资源";
    self.downloader = [[NCLRResourceDownloader alloc] initWithConcurrency:concurrency];

    dispatch_async(_queue, ^{
        void (^finish)(NSString *) = ^(NSString *error) {
            [self.downloader invalidate];
            self.downloader = nil;
            if (error && !self.cancelRequested) NCLRLog(@"resource preparation failed: %@", error);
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

        NSDictionary *version = [self resourceVersionInCache:cache report:report error:&error];
        if (!version) { finish(error); return; }

        NSDictionary *client = version[@"downloads"][@"client"];
        NSDictionary *assets = version[@"assetIndex"];
        if (![self prepareFile:jarPath metadata:client preferMirror:preferMirror
                       startValue:0.03 endValue:0.08 report:report error:&error]) {
            finish(error);
            return;
        }
        NSData *indexData = [self prepareFile:indexPath metadata:assets preferMirror:preferMirror
                                    startValue:0.08 endValue:0.09 report:report error:&error];
        if (!indexData) { finish(error); return; }
        id index = [NSJSONSerialization JSONObjectWithData:indexData options:0 error:nil];
        NSDictionary *objectsMap = [index isKindOfClass:NSDictionary.class] ? index[@"objects"] : nil;
        if (![objectsMap isKindOfClass:NSDictionary.class] || objectsMap.count == 0) {
            finish(@"资源索引缺少资源列表");
            return;
        }
        NSArray<NSString *> *names = [objectsMap.allKeys sortedArrayUsingSelector:@selector(compare:)];
        NSMutableDictionary<NSString *, NSNumber *> *sizes = [NSMutableDictionary dictionary];
        for (NSString *name in names) {
            id object = objectsMap[name];
            NSString *hash = [object isKindOfClass:NSDictionary.class] ? NCLRString(object[@"hash"]) : nil;
            NSNumber *size = hash ? object[@"size"] : nil;
            if (!NCLRIsResourceSHA1(hash) || ![size isKindOfClass:NSNumber.class] ||
                size.longLongValue < 0 || size.unsignedLongLongValue > UINT32_MAX ||
                (sizes[hash] && ![sizes[hash] isEqualToNumber:size])) {
                finish(@"资源索引中的校验值或文件大小无效");
                return;
            }
            sizes[hash] = size;
        }

        NCLRLog(@"resource objects starting: source=%@, concurrency=%ld",
                preferMirror ? @"BMCLAPI" : @"Mojang", (long)concurrency);
        NSMutableArray<NSString *> *pending = [NSMutableArray array];
        unsigned long long totalBytes = 0;
        unsigned long long cachedBytes = 0;
        NSUInteger scanned = 0;
        NSTimeInterval lastScanReport = 0;
        for (NSString *hash in sizes) {
            @autoreleasepool {
                if (self.cancelRequested) { finish(@"下载已取消"); return; }
                NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
                if (now - lastScanReport >= 0.25) {
                    report([NSString stringWithFormat:@"校验本地资源缓存 %lu/%lu…",
                            (unsigned long)scanned, (unsigned long)sizes.count], 0.09);
                    lastScanReport = now;
                }
                scanned++;
                NSNumber *size = sizes[hash];
                totalBytes += size.unsignedLongLongValue;
                NSData *cached = [NSData dataWithContentsOfFile:NCLRResourceObjectPath(objects, hash)
                                                       options:NSDataReadingMappedIfSafe error:nil];
                if (NCLRResourceDataMatches(cached, hash, size)) cachedBytes += size.unsignedLongLongValue;
                else [pending addObject:hash];
            }
        }
        [pending sortUsingComparator:^NSComparisonResult(NSString *a, NSString *b) {
            return [sizes[b] compare:sizes[a]];
        }];

        NSLock *state = [NSLock new];
        NSUInteger cachedCount = sizes.count - pending.count;
        __block NSUInteger done = cachedCount;
        __block NSUInteger mirrorCount = 0, officialCount = 0;
        __block unsigned long long transferred = 0;
        __block unsigned long long wireBytes = 0;
        NSMutableDictionary<NSString *, NSNumber *> *inFlight = [NSMutableDictionary dictionary];
        NSMutableDictionary<NSString *, NSError *> *failures = [NSMutableDictionary dictionary];
        __block NSUInteger consecutiveFailures = 0;
        __block BOOL halted = NO;
        __block NSError *lastFailure = nil;
        __block BOOL retrying = NO;
        NSTimeInterval started = NSProcessInfo.processInfo.systemUptime;
        __block NSTimeInterval lastByteAt = started, lastSampleAt = started, lastUpdate = 0;
        __block unsigned long long lastSampleBytes = 0;
        __block double speed = 0;
        unsigned long long expectedBytes = totalBytes;
        unsigned long long bytesOnDisk = cachedBytes;
        // Call while holding state, or between batches when no workers are active.
        void (^reportAssets)(NSTimeInterval) = ^(NSTimeInterval now) {
            if (now - lastSampleAt >= 0.8) {
                double instantaneous = (wireBytes - lastSampleBytes) / (now - lastSampleAt);
                speed = lastSampleBytes ? 0.55 * instantaneous + 0.45 * speed : instantaneous;
                lastSampleAt = now;
                lastSampleBytes = wireBytes;
            }
            float fraction = expectedBytes ? (double)(bytesOnDisk + transferred) / expectedBytes : (double)done / sizes.count;
            NSString *activity = now - lastByteAt >= 4.0 ? @"等待服务器数据" : @"连接服务器";
            if (now - lastByteAt < 4.0 && wireBytes > 0 && speed >= 1.0) {
                activity = [NSString stringWithFormat:@"%@/s", NCLRDownloadByteCount((unsigned long long)speed)];
            }
            NSString *line = [NSString stringWithFormat:@"%@ %lu/%lu · %@ · %.1f%%",
                    retrying ? @"补下载资源" : @"下载资源", (unsigned long)done,
                    (unsigned long)sizes.count, activity, 100.0 * fraction];
            if (preferMirror) {
                line = [line stringByAppendingFormat:@"\nBMCLAPI %lu / 官方 %lu",
                        (unsigned long)mirrorCount, (unsigned long)officialCount];
            }
            report(line, 0.09 + 0.81 * fraction);
        };
        void (^downloadBatch)(NSArray<NSString *> *, NSInteger) = ^(NSArray<NSString *> *batch, NSInteger limit) {
            NSOperationQueue *assetQueue = [NSOperationQueue new];
            assetQueue.maxConcurrentOperationCount = limit;
            for (NSString *hash in batch) {
                [assetQueue addOperationWithBlock:^{
                    @autoreleasepool {
                        [state lock];
                        BOOL stopped = halted || self.cancelRequested;
                        [state unlock];
                        if (stopped) return;
                        NSString *prefix = [hash substringToIndex:2];
                        NSURL *url = [NSURL URLWithString:[NSString stringWithFormat:
                            @"https://resources.download.minecraft.net/%@/%@", prefix, hash]];
                        NSError *problem = nil;
                        BOOL usedMirror = NO;
                        NSData *data = [self.downloader fetchResource:url
                            toPath:NCLRResourceObjectPath(objects, hash) sha1:hash size:sizes[hash]
                            preferMirror:preferMirror usedMirror:&usedMirror
                            progress:^(unsigned long long bytes, NSString *host) {
                                [state lock];
                                unsigned long long previous = inFlight[hash].unsignedLongLongValue;
                                NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
                                if (bytes > previous) {
                                    wireBytes += bytes - previous;
                                    lastByteAt = now;
                                }
                                inFlight[hash] = @(bytes);
                                if (now - lastUpdate >= 0.25) {
                                    lastUpdate = now;
                                    reportAssets(now);
                                }
                                [state unlock];
                            } error:&problem];

                        [state lock];
                        [inFlight removeObjectForKey:hash];
                        if (data) {
                            [failures removeObjectForKey:hash];
                            consecutiveFailures = 0;
                            done++;
                            if (usedMirror) mirrorCount++;
                            else officialCount++;
                            transferred += data.length;
                            if (done == sizes.count) reportAssets(NSProcessInfo.processInfo.systemUptime);
                        } else if (!self.cancelRequested) {
                            failures[hash] = problem;
                            lastFailure = problem;
                            consecutiveFailures++;
                            halted = halted || [problem.domain isEqualToString:NCLRResourceStorageErrorDomain] ||
                                ([problem.domain isEqualToString:NSURLErrorDomain] &&
                                 problem.code == NSURLErrorNotConnectedToInternet) ||
                                consecutiveFailures >= 12;
                        }
                        [state unlock];
                    }
                }];
            }
            [assetQueue waitUntilAllOperationsAreFinished];
        };

        reportAssets(started);
        downloadBatch(pending, concurrency);
        if (failures.count && !halted && !self.cancelRequested) {
            retrying = YES;
            reportAssets(NSProcessInfo.processInfo.systemUptime);
            downloadBatch(failures.allKeys, MIN(4, concurrency));
        }
        if (self.cancelRequested) { finish(@"下载已取消"); return; }
        if (done != sizes.count) {
            NSString *reason = lastFailure.localizedDescription ?: @"有资源未完成下载";
            finish([NSString stringWithFormat:@"已保存 %lu/%lu 个资源。%@。再次启动可继续下载。",
                    (unsigned long)done, (unsigned long)sizes.count, reason]);
            return;
        }
        NCLRLog(@"resource objects: BMCLAPI=%lu Mojang=%lu cache=%lu",
                (unsigned long)mirrorCount, (unsigned long)officialCount, (unsigned long)cachedCount);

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
            NSString *messageText = [NSString stringWithUTF8String:message];
            horizon_ios_free_string((char *)message);
            finish(messageText);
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
@property (nonatomic, strong) NSLayoutConstraint *sidebarWidth;
@property (nonatomic, weak) UIImageView *departingSidebarScene;
@property (nonatomic, strong) NCLRSidebarController *sidebarController;
@property (nonatomic) NSUInteger accountAvatarRevision;
@property (nonatomic, strong) UIView *content;
@property (nonatomic, assign) NSInteger page;
@property (nonatomic, assign) NSInteger initialPage;
@property (nonatomic, strong) NCLRPageTransitionCoordinator *pageTransitionCoordinator;
@property (nonatomic, strong) UIViewController *currentPageController;
@property (nonatomic, strong) UIViewController *outgoingPageController;
@property (nonatomic, assign) NSUInteger transitionGeneration;
@property (nonatomic, assign) BOOL hasDisplayedPage;
@property (nonatomic, assign) BOOL transitionInFlight;
@property (nonatomic, assign) NSInteger pendingDownloadCategory;
@property (nonatomic, copy) NSDictionary *pendingDownloadRoute;
- (void)showDownloadCenterForCategory:(NSInteger)category route:(nullable NSDictionary *)route;
@end

@implementation NCLRRootController
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = NCLRCanvas();
    [NSNotificationCenter.defaultCenter addObserver:self
                                           selector:@selector(resourcesDidChange:)
                                               name:@"NCLRResourcesDidChange"
                                             object:nil];

    self.sidebar = [[UIView alloc] init];
    self.sidebar.translatesAutoresizingMaskIntoConstraints = NO;
    self.sidebar.backgroundColor = NCLRCanvas();
    self.sidebar.clipsToBounds = YES;
    [self.view addSubview:self.sidebar];

    self.content = [[UIView alloc] init];
    self.content.translatesAutoresizingMaskIntoConstraints = NO;
    self.content.clipsToBounds = NO;
    [self.view insertSubview:self.content belowSubview:self.sidebar];
    self.sidebarWidth = [self.sidebar.widthAnchor constraintEqualToConstant:NCLRLauncherSidebarWidth];
    [NSLayoutConstraint activateConstraints:@[
        [self.sidebar.leadingAnchor constraintEqualToAnchor:self.view.leadingAnchor],
        [self.sidebar.topAnchor constraintEqualToAnchor:self.view.topAnchor],
        [self.sidebar.bottomAnchor constraintEqualToAnchor:self.view.bottomAnchor],
        self.sidebarWidth,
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
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(authSessionChanged:)
                                                 name:NCLRAuthSessionChangedNotification
                                               object:nil];
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(renewAccountOnForeground:)
                                                 name:UIApplicationDidBecomeActiveNotification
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

- (void)resourcesDidChange:(NSNotification *)notification {
    (void)notification;
    [NCLRStore.shared reloadMods];
    if ([self.currentPageController isKindOfClass:NCLRHomeController.class])
        [(NCLRHomeController *)self.currentPageController refreshCounts];
    if (self.page >= 2 && self.page <= 4) [self reloadCurrentPage];
    else if (self.page == NCLRMultiplayerPage) [self reloadCurrentPage];
}

- (void)authSessionChanged:(NSNotification *)notification {
    [self refreshAccount];
    if ([self.currentPageController isKindOfClass:NCLRAccountController.class]) {
        NCLRAccountController *account = (NCLRAccountController *)self.currentPageController;
        [account renderAccounts];
        if (account.nativeAccountSheet && [account.sheetPage isEqualToString:@"settings"]) {
            [account renderSettings];
        }
    }
}

- (void)renewAccountOnForeground:(NSNotification *)notification {
    if (NCLRHardwareGameActive) return;
    [NCLRAuth.shared refreshSelectedAccount:^(NSError *error) {
        if (!error) return;
        [self showPage:NCLRAccountPage];
        dispatch_async(dispatch_get_main_queue(), ^{
            NSString *title = error.code == NCLRAuthSessionErrorAuthorizationRequired
                ? @"登录已过期" : @"登录续期失败";
            UIAlertController *alert = [UIAlertController alertControllerWithTitle:title
                message:error.localizedDescription preferredStyle:UIAlertControllerStyleAlert];
            [alert addAction:[UIAlertAction actionWithTitle:@"好" style:UIAlertActionStyleDefault handler:nil]];
            [self presentViewController:alert animated:YES completion:nil];
        });
    }];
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
    [self updateAccountSidebar];
    [self.pageTransitionCoordinator updateSnapshotFrame];
}

- (void)updateAccountSidebar {
    BOOL compactAccount = self.page == NCLRAccountPage && CGRectGetWidth(self.view.bounds) < 480;
    self.sidebar.hidden = compactAccount;
    CGFloat width = compactAccount ? 0.0 : NCLRLauncherSidebarWidth;
    if (self.sidebarWidth.constant != width) self.sidebarWidth.constant = width;
    if ([self.currentPageController isKindOfClass:NCLRAccountController.class]) {
        NCLRAccountController *account = (NCLRAccountController *)self.currentPageController;
        [account.wardrobe setShowsReturnToLauncher:compactAccount];
    }
}

- (UIInterfaceOrientationMask)supportedInterfaceOrientations {
    return UIInterfaceOrientationMaskLandscape;
}

- (BOOL)prefersHomeIndicatorAutoHidden {
    return YES;
}
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures {
    return UIRectEdgeBottom;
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

- (void)showDownloadCenterForCategory:(NSInteger)category route:(NSDictionary *)route {
    self.pendingDownloadCategory = category;
    self.pendingDownloadRoute = route;
    [self showPage:NCLRDownloadPage];
}

- (void)reloadCurrentPage {
    [self transitionToPage:self.page forceReload:YES];
}

- (void)updateNavigationSelectionForPage:(NSInteger)page animated:(BOOL)animated {
    BOOL home = page == 0;
    BOOL changesStyle = home != [self.currentPageController isKindOfClass:NCLRHomeController.class];
    BOOL animateStyle = changesStyle && animated && !UIAccessibilityIsReduceMotionEnabled();
    // On a rapid return, let the last fade finish over the incoming scene.
    if (!animated || (changesStyle && !home) || UIAccessibilityIsReduceMotionEnabled()) {
        [self.departingSidebarScene removeFromSuperview];
    }
    self.sidebar.backgroundColor = home ? UIColor.clearColor : NCLRCanvas();
    if (animateStyle && !home) {
        // Page snapshots cover only the content column. Keep the actual scene behind
        // the glass until it flattens, even if the home controller is detached now.
        NCLRHomeController *outgoing = (NCLRHomeController *)self.currentPageController;
        UIImageView *scene = [[UIImageView alloc] initWithImage:outgoing.sceneView.image];
        scene.backgroundColor = outgoing.sceneView.backgroundColor;
        scene.contentMode = outgoing.sceneView.contentMode;
        scene.clipsToBounds = YES;
        scene.frame = self.view.bounds;
        scene.userInteractionEnabled = NO;
        [self.sidebar insertSubview:scene atIndex:0];
        self.departingSidebarScene = scene;
        [UIView animateWithDuration:0.336 delay:0
                            options:UIViewAnimationOptionAllowUserInteraction | UIViewAnimationOptionCurveEaseInOut
                         animations:^{ scene.alpha = 0; }
                         completion:^(BOOL finished) { [scene removeFromSuperview]; }];
    }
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
            c.downloadCategory = 1;
            c.directoryName = @"shaderpacks";
            c.emptyText = @"还没有光影包。点击右上角导入 .zip / .hshader，或直接放入 shaderpacks 文件夹。";
            c.extensions = @[@"zip", @"hshader"];
            controller = c;
            break;
        }
        case 4: {
            NCLRPackController *c = [[NCLRPackController alloc] init];
            c.pageTitle = @"资源包";
            c.downloadCategory = 2;
            c.directoryName = @"resourcepacks";
            c.emptyText = @"还没有资源包。点击右上角导入 .zip，或直接放入 resourcepacks 文件夹。";
            c.extensions = @[@"zip"];
            controller = c;
            break;
        }
        case NCLRDownloadPage: {
            NSString *gameVersion = NCLRStore.shared.selected.gameVersion ?: @"26.3";
            NCLRDownloadCenterController *download = [[NCLRDownloadCenterController alloc]
                initWithGameHome:NCLRStore.shared.instanceDirectory
                      resourceHome:NCLRStore.shared.resourceHome
                      gameVersion:gameVersion
                  initialCategory:self.pendingDownloadCategory
                             route:self.pendingDownloadRoute
                           palette:NCLRLauncherPalette()];
            controller = download;
            self.pendingDownloadCategory = 0;
            self.pendingDownloadRoute = nil;
            break;
        }
        case NCLRMultiplayerPage: {
            NCLRStore *store = NCLRStore.shared;
            NSMutableArray<NSDictionary *> *mods = [NSMutableArray arrayWithCapacity:store.mods.count];
            for (NCLRMod *mod in store.mods) {
                [mods addObject:@{
                    @"id": mod.identifier ?: @"", @"name": mod.name ?: @"",
                    @"version": mod.version ?: @"", @"side": mod.side ?: @"client",
                    @"enabled": @(mod.enabled), @"versionMismatch": @(mod.versionMismatch),
                    @"loadFailure": mod.loadFailure ?: @"",
                }];
            }
            __weak typeof(self) weakSelf = self;
            controller = [[NCLRMultiplayerRoomsController alloc]
                initWithGameHome:store.instanceDirectory
                      instanceID:store.selected.storageID
                    instanceName:store.selected.name ?: @"当前实例"
                     gameVersion:store.selected.gameVersion ?: @""
                             mods:mods
                   launchHandler:^{ [weakSelf showPage:0]; }
                          palette:NCLRLauncherPalette()];
            break;
        }
        case NCLRTouchPage: controller = [[NCLRTouchPageController alloc] init]; break;
        case NCLRSettingsPage: controller = [[NCLRSettingsController alloc] init]; break;
        case NCLRAccountPage: controller = [[NCLRAccountController alloc] init]; break;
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
    if ([controller isKindOfClass:NCLRHomeController.class]) {
        __weak typeof(self) weakSelf = self;
        ((NCLRHomeController *)controller).onOpenPage = ^(NSInteger target) { [weakSelf showPage:target]; };
    }
    if ([controller isKindOfClass:[NCLRPageController class]]) {
        __weak typeof(self) weakSelf = self;
        ((NCLRPageController *)controller).onDataChanged = ^{
            [weakSelf reloadCurrentPage];
        };
        ((NCLRPageController *)controller).onOpenAccount = ^{ [weakSelf showPage:NCLRAccountPage]; };
        ((NCLRPageController *)controller).onOpenDownload = ^(NSInteger category) {
            [weakSelf showDownloadCenterForCategory:category route:nil];
        };
    }
    if (page == NCLRAccountPage) {
        NCLRAccountController *account = (NCLRAccountController *)controller;
        NSInteger returnPage = previousPage == NCLRAccountPage ? 0 : previousPage;
        __weak typeof(self) weakSelf = self;
        account.onReturnToLauncher = ^{ [weakSelf showPage:returnPage]; };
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
    [self updateAccountSidebar];
    [self renewAccountOnForeground:nil];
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
    NSDictionary *account = NCLRAuth.shared.selectedAccount;
    NSString *name = account[@"name"] ?: @"未登录";
    NSString *detail = account ? NCLRAccountKind(account) : @"添加账号";
    NSUInteger revision = ++self.accountAvatarRevision;
    __weak typeof(self) weakSelf = self;
    NCLRLoadAccountPreview(account, YES, ^(UIImage *skin, UIImage *cape, BOOL slim) {
        if (weakSelf.accountAvatarRevision != revision) return;
        [weakSelf.sidebarController updateAccountWithName:name detail:detail avatarImage:NCLRSkinHeadImage(skin)];
    });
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

@interface NCLRLaunchIntro : UIView
@property(nonatomic, weak) NCLRRootController *host;
@property(nonatomic, weak) UIImageView *destination;
@property(nonatomic, strong) UIView *canvas;
@property(nonatomic, strong) CAGradientLayer *glow;
@property(nonatomic, strong) UIImageView *logo;
@property(nonatomic, strong) UILabel *word;
@property(nonatomic, strong) UIViewPropertyAnimator *focus;
@property(nonatomic, strong) AVAudioPlayer *chime;
@property(nonatomic, copy) void (^onFinish)(void);
@property(nonatomic, strong) CADisplayLink *clock;
@property(nonatomic) CFTimeInterval startTime;
- (void)begin;
- (void)finish;
@end

static CGFloat NCLRIntroEase(CGFloat x) {
    x = MIN(1, MAX(0, x));
    return x * x * x * (10 + x * (6 * x - 15));
}

@implementation NCLRLaunchIntro
- (instancetype)initWithHost:(NCLRRootController *)host {
    self = [super initWithFrame:host.view.bounds];
    if (!self) return nil;
    self.host = host;
    self.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
    self.accessibilityElementsHidden = YES;
    UIVisualEffectView *blur = [[UIVisualEffectView alloc] initWithEffect:nil];
    blur.frame = self.bounds;
    blur.autoresizingMask = self.autoresizingMask;
    [self addSubview:blur];
    self.focus = [[UIViewPropertyAnimator alloc] initWithDuration:1 curve:UIViewAnimationCurveLinear animations:^{
        blur.effect = [UIBlurEffect effectWithStyle:UIBlurEffectStyleSystemUltraThinMaterial];
    }];
    self.focus.scrubsLinearly = YES;
    self.canvas = [[UIView alloc] initWithFrame:self.bounds];
    self.canvas.autoresizingMask = self.autoresizingMask;
    [self addSubview:self.canvas];
    self.glow = [CAGradientLayer layer];
    self.glow.type = kCAGradientLayerRadial;
    self.glow.startPoint = CGPointMake(0.5, 0.45);
    self.glow.endPoint = CGPointMake(1, 1);
    UIColor *inner = NCLRDarkMode ? [UIColor colorWithRed:.063 green:.114 blue:.118 alpha:1]
                                  : [UIColor colorWithRed:.914 green:.973 blue:.957 alpha:1];
    UIColor *outer = NCLRDarkMode ? [UIColor colorWithWhite:.04 alpha:1]
                                  : [UIColor colorWithWhite:.98 alpha:1];
    self.glow.colors = @[(id)inner.CGColor, (id)outer.CGColor];
    [self.canvas.layer addSublayer:self.glow];
    UIImage *image = [UIImage imageNamed:NCLRDarkMode ? @"BrandIconDark" : @"BrandIcon"];
    self.logo = [[UIImageView alloc] initWithImage:image ?: [UIImage imageNamed:@"BrandIcon"]];
    self.logo.contentMode = UIViewContentModeScaleAspectFit;
    self.logo.layer.cornerCurve = kCACornerCurveContinuous;
    self.logo.clipsToBounds = YES;
    self.logo.alpha = 0;
    [self addSubview:self.logo];
    self.word = [[UILabel alloc] init];
    self.word.textAlignment = NSTextAlignmentCenter;
    self.word.alpha = 0;
    [self addSubview:self.word];
    [self addGestureRecognizer:[[UITapGestureRecognizer alloc] initWithTarget:self action:@selector(skip:)]];
    return self;
}

- (void)skip:(UITapGestureRecognizer *)tap { [self finish]; }

- (void)layoutSubviews {
    [super layoutSubviews];
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    self.glow.frame = self.bounds;
    [CATransaction commit];
    CGFloat unit = MIN(200, MIN(self.bounds.size.width, self.bounds.size.height) * .282);
    self.word.attributedText = [[NSAttributedString alloc] initWithString:@"NCLR" attributes:@{
        NSFontAttributeName: [UIFont systemFontOfSize:unit * .153 weight:UIFontWeightSemibold],
        NSKernAttributeName: @(unit * .042),
        NSForegroundColorAttributeName: NCLRDarkMode ? [UIColor colorWithRed:.80 green:.91 blue:.88 alpha:1]
                                                    : [UIColor colorWithRed:.12 green:.22 blue:.21 alpha:1]
    }];
}

- (void)begin {
    if (!self.superview || self.clock || self.startTime > 0) return;
    if (UIAccessibilityIsReduceMotionEnabled() || !self.logo.image || self.host.page != 0) {
        [self finish];
        return;
    }
    NSURL *url = [NSBundle.mainBundle URLForResource:@"NCLRMint" withExtension:@"wav"];
    AVAudioSession *session = AVAudioSession.sharedInstance;
    if (url && !session.secondaryAudioShouldBeSilencedHint && ![session isOtherAudioPlaying]) {
        self.chime = [[AVAudioPlayer alloc] initWithContentsOfURL:url error:nil];
        [self.chime play];
    }
    self.startTime = CACurrentMediaTime();
    self.clock = [CADisplayLink displayLinkWithTarget:self selector:@selector(step:)];
    [self.clock addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
}

- (void)step:(CADisplayLink *)clock {
    CGFloat t = CACurrentMediaTime() - self.startTime;
    NCLRRootController *root = self.host;
    if (t >= 3.46 || !self.window || self.window.rootViewController != root ||
        root.page != 0 || UIAccessibilityIsReduceMotionEnabled()) {
        [self finish];
        return;
    }
    UIImageView *target = root.sidebarController.brandImageView;
    if (target != self.destination) {
        self.destination.hidden = NO;
        self.destination = target;
        target.hidden = YES;
    }
    CGRect bounds = self.bounds;
    CGFloat unit = MIN(200, MIN(bounds.size.width, bounds.size.height) * .282);
    CGFloat enter = NCLRIntroEase(t / .64);
    CGFloat lift = NCLRIntroEase((t - .46) / .59);
    CGFloat u = NCLRIntroEase((t - 2.5) / .84);
    CGFloat reveal = NCLRIntroEase((t - 2.58) / .88);
    CGFloat side = unit * (.776 + .277 * enter - .053 * NCLRIntroEase((t - .54) / .41));
    CGPoint center = CGPointMake(CGRectGetMidX(bounds), CGRectGetMidY(bounds) + unit * (.082 * (1-enter) - .214 * lift));
    CGRect end = target.window == self.window ? [target convertRect:target.bounds toView:self] : CGRectZero;
    BOOL valid = !CGRectIsEmpty(end) && CGRectContainsRect(bounds, end);
    if (valid) {
        center.x += (CGRectGetMidX(end) - center.x) * u;
        center.y += (CGRectGetMidY(end) - center.y) * u - unit * .178 * sin(M_PI*u);
        side += (MIN(end.size.width, end.size.height) - side) * u;
    }
    self.logo.bounds = CGRectMake(0, 0, side, side);
    self.logo.center = center;
    self.logo.layer.cornerRadius = side * 10 / 34;
    self.logo.alpha = NCLRIntroEase(t/.43) * (valid ? 1 : 1-u);
    CGFloat fadeIn = NCLRIntroEase((t-.62)/.54);
    self.word.bounds = CGRectMake(0, 0, unit*1.6, unit*.3);
    self.word.center = CGPointMake(CGRectGetMidX(bounds), CGRectGetMidY(bounds) + unit * (.54 + .056 * (1-fadeIn)));
    self.word.alpha = fadeIn * (1-NCLRIntroEase((t-2.45)/.29));
    if (t > 2.5) {
        if (!UIAccessibilityIsReduceTransparencyEnabled()) self.focus.fractionComplete = .96 * (1-reveal);
        self.canvas.alpha = 1-reveal;
        root.sidebar.alpha = NCLRIntroEase((t-2.58)/.77);
        root.content.alpha = NCLRIntroEase((t-2.69)/.77);
    }
}

- (void)tearDown {
    [self.clock invalidate];
    self.clock = nil;
    [self.chime stop];
    self.chime = nil;
    if (self.focus.state == UIViewAnimatingStateActive) [self.focus stopAnimation:YES];
    self.destination.hidden = NO;
    self.host.sidebar.alpha = 1;
    self.host.content.alpha = 1;
    if (self.onFinish) {
        dispatch_async(dispatch_get_main_queue(), self.onFinish);
        self.onFinish = nil;
    }
}

- (void)finish {
    [self tearDown];
    [self removeFromSuperview];
}

- (void)didMoveToWindow {
    [super didMoveToWindow];
    if (!self.window && self.clock) {
        // Already being detached by a root replacement.
        [self tearDown];
    }
}
@end

@interface NCLRSceneDelegate : UIResponder <UIWindowSceneDelegate>
@property (nonatomic, strong) UIWindow *window;
@property (nonatomic) BOOL homeIndicatorRefreshPending;
@property (nonatomic) BOOL networkPromptPending;
- (void)warmUpWhenActive;
@property (nonatomic, weak) NCLRLaunchIntro *intro;
- (void)scheduleHomeIndicatorRefresh;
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
- (void)warmUpWhenActive {
    if (!self.networkPromptPending || self.intro.superview ||
        self.window.windowScene.activationState != UISceneActivationStateForegroundActive) return;
    self.networkPromptPending = NO;
    NCLRWarmUpNetwork();
    [[NCLRLocalNetworkPermission shared] askOnFirstLaunch];
}

// A system overlay can leave the home indicator visible without recreating
// the game window. Resolve the key window after the transition: winit owns
// a separate window, and the transparent touch overlay never becomes key.
- (void)scheduleHomeIndicatorRefresh {
    if (self.homeIndicatorRefreshPending) return;
    self.homeIndicatorRefreshPending = YES;
    __weak typeof(self) weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 350 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        NCLRSceneDelegate *owner = weakSelf;
        owner.homeIndicatorRefreshPending = NO;
        UIWindowScene *scene = owner.window.windowScene;
        if (!scene || scene.activationState != UISceneActivationStateForegroundActive) return;
        UIWindow *window = scene.keyWindow;
        if (!window || window.hidden || window.alpha < 0.01) return;
        UIViewController *controller = window.rootViewController;
        while (controller) {
            [controller setNeedsUpdateOfHomeIndicatorAutoHidden];
            [controller setNeedsUpdateOfScreenEdgesDeferringSystemGestures];
            controller = controller.presentedViewController;
        }
    });
}

- (void)windowBecameKey:(NSNotification *)note {
    UIWindow *window = note.object;
    if (window.windowScene == self.window.windowScene) [self scheduleHomeIndicatorRefresh];
}

- (void)keyboardDidHide:(NSNotification *)note {
    if (self.window.windowScene.activationState == UISceneActivationStateForegroundActive) {
        [self scheduleHomeIndicatorRefresh];
    }
}

- (void)sceneWillResignActive:(UIScene *)scene {
    [self.intro finish];
    self.intro = nil;
}

- (void)sceneDidDisconnect:(UIScene *)scene {
    [self.intro finish];
    self.intro = nil;
    [NSNotificationCenter.defaultCenter removeObserver:self name:UIWindowDidBecomeKeyNotification object:nil];
    [NSNotificationCenter.defaultCenter removeObserver:self name:UIKeyboardDidHideNotification object:nil];
}

- (void)openCommunityURL:(NSURL *)url {
    NSDictionary *route = NCLRCommunityLink(url);
    if (!route) return;
    [self.intro finish];
    self.intro = nil;
    UIViewController *root = self.window.rootViewController;
    if ([root isKindOfClass:NCLRRootController.class]) {
        [(NCLRRootController *)root showDownloadCenterForCategory:0 route:route];
    }
}

- (UIInterfaceOrientationMask)supportedInterfaceOrientationsForWindowScene:(UIWindowScene *)windowScene API_AVAILABLE(ios(27.0)) {
    UIViewController *root = self.window.rootViewController;
    return [root isKindOfClass:NCLRRootController.class] ? root.supportedInterfaceOrientations : UIInterfaceOrientationMaskLandscape;
}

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
    NCLRRootController *launcher = [[NCLRRootController alloc] init];
    self.window.rootViewController = launcher;
    // Scene connections run on the main thread. Consume the process launch
    // even for direct links, so a later iPad window cannot replay it.
    static BOOL didConnectLauncher = NO;
    BOOL cold = !didConnectLauncher;
    didConnectLauncher = YES;
    if (cold && NCLRLaunchIntroEnabled() && !connectionOptions.URLContexts.count && !connectionOptions.userActivities.count &&
        !UIAccessibilityIsReduceMotionEnabled()) {
        NCLRLaunchIntro *intro = [[NCLRLaunchIntro alloc] initWithHost:launcher];
        [launcher.view addSubview:intro];
        self.intro = intro;
    }
    self.window.windowLevel = UIWindowLevelNormal;
    NSNotificationCenter *notifications = NSNotificationCenter.defaultCenter;
    [notifications addObserver:self selector:@selector(windowBecameKey:) name:UIWindowDidBecomeKeyNotification object:nil];
    [notifications addObserver:self selector:@selector(keyboardDidHide:) name:UIKeyboardDidHideNotification object:nil];
    [self.window makeKeyAndVisible];
    for (UIOpenURLContext *context in connectionOptions.URLContexts) {
        [self openCommunityURL:context.URL];
    }
    [[NCLRHardwareInput shared] start];
    // A permission alert deactivates the scene. Ask after the intro, or
    // on the next activation if a background transition interrupted it.
    self.networkPromptPending = YES;
    __weak typeof(self) weakOwner = self;
    dispatch_block_t warmUp = ^{ [weakOwner warmUpWhenActive]; };
    if (self.intro) self.intro.onFinish = warmUp;
    else dispatch_async(dispatch_get_main_queue(), warmUp);
}

- (void)scene:(UIScene *)scene openURLContexts:(NSSet<UIOpenURLContext *> *)URLContexts {
    for (UIOpenURLContext *context in URLContexts) {
        [self openCommunityURL:context.URL];
    }
}

// Returning from the background, or from the keyboard's dictation screen, leaves the
// session deactivated on some devices; the game's output stays silent until it is armed
// again and the engine reopens its stream. Activating the mixable category here does not
// take the output from another player.
- (void)sceneDidBecomeActive:(UIScene *)scene {
    [self.intro begin];
    [self warmUpWhenActive];
    NCLRRecoverGameAudio(@"returning to the foreground");
    [self scheduleHomeIndicatorRefresh];
}
@end

// Type to Siri can take a bottom-edge tap without deactivating the scene.
// Observe only; never consume the event or install a gesture recognizer.
static void NCLRObserveHomeIndicatorTouches(UIEvent *event) {
    if (event.type != UIEventTypeTouches) return;
    for (UITouch *touch in event.allTouches) {
        if (touch.type != UITouchTypeDirect) continue;
        if (touch.phase != UITouchPhaseEnded && touch.phase != UITouchPhaseCancelled) continue;
        UIWindow *window = touch.window;
        if (!window) continue;
        CGFloat bottom = CGRectGetMaxY(window.bounds) - MAX(window.safeAreaInsets.bottom, 24.0);
        if (touch.phase != UITouchPhaseCancelled && [touch locationInView:window].y < bottom) continue;
        id delegate = window.windowScene.delegate;
        if ([delegate isKindOfClass:NCLRSceneDelegate.class]) {
            [(NCLRSceneDelegate *)delegate scheduleHomeIndicatorRefresh];
        }
    }
}

@interface NCLRApplication : UIApplication
@end

@implementation NCLRApplication
- (void)sendEvent:(UIEvent *)event {
    if ((event.type == UIEventTypeTouches &&
        [event.allTouches.anyObject.window isKindOfClass:NCLRLoadingWindow.class]) ||
        [event.allTouches.anyObject.window isKindOfClass:NCLRMenuWindow.class]) {
        [super sendEvent:event];
        return;
    }
    NCLRObserveHomeIndicatorTouches(event);
    NCLRObserveGameTouches(event);
    NCLRHardwareInput *input = NCLRHardwareInput.shared;
    BOOL legacyTouch = NCLRLegacyTouchDispatch();
    if (legacyTouch) {
        NCLRLegacyUIKitDispatchDepth += 1;
        NCLRTouchForwarder *forwarder = input.touchForwarder;
        BOOL logEvent = NO;
        if (NCLRHardwareGameActive && event.type == UIEventTypeTouches) {
            static NSUInteger directEvents, otherEvents;
            for (UITouch *touch in event.allTouches) {
                if (touch.phase != UITouchPhaseBegan) continue;
                NSUInteger *count = touch.type == UITouchTypeDirect ? &directEvents : &otherEvents;
                if (*count >= 16) continue;
                *count += 1;
                logEvent = YES;
                break;
            }
        }
        if (logEvent) NCLRLogLegacyTouchEvent(event, input.touchOverlayWindow, forwarder.gameView.window, @"before UIKit");
        NSSet<UITouch *> *previousTouches = forwarder.preDispatchedTouches;
        [forwarder dispatchLegacyTouchEvent:event];
        [super sendEvent:event];
        if (logEvent) NCLRLogLegacyTouchEvent(event, input.touchOverlayWindow, input.touchForwarder.gameView.window, @"after UIKit");
        forwarder.preDispatchedTouches = previousTouches;
        UITouch *mouseContact = forwarder.mouseContact;
        if (mouseContact && (mouseContact.phase == UITouchPhaseEnded || mouseContact.phase == UITouchPhaseCancelled)) {
            forwarder.mouseContact = nil;
        }
    } else {
        if ([input consumePhoneMouseTouchEvent:event]) return;
        [super sendEvent:event];
    }
    [input handlePointerEvent:event];
    if (legacyTouch) NCLRLegacyUIKitDispatchDepth -= 1;
}
@end

@interface NCLRAppDelegate : UIResponder <UIApplicationDelegate>
@end

static UIWindow *NCLRIMEKeyWindow(void) {
    UIWindow *game = NCLRHardwareInput.shared.touchForwarder.gameView.window;
    if (game.isKeyWindow && !game.hidden) return game;
    UIWindow *fallback = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (window.hidden || window.alpha < 0.01 || !window.userInteractionEnabled) continue;
            if (window.isKeyWindow) return window;
            if (!fallback) fallback = window;
        }
    }
    return fallback;
}

// The shell owns the text-input responder while the game wants the keyboard.
// Winit's view only implements UIKeyInput, which cannot compose Chinese; a real
// UITextView can, and its committed text goes to the game as WindowEvent::Ime.
// Its shadow text only holds what was typed since this keyboard opened, while
// the game field can hold older text; a Backspace must reach the game even
// when the view itself has nothing left to delete.
static void NCLRTextInputBackspace(void) {
    horizon_ios_hardware_key(0x2A, 1, 0, 0);
    horizon_ios_hardware_key(0x2A, 0, 0, 0);
}

@interface NCLRTextInputView : UITextView
@end

@implementation NCLRTextInputView
- (void)deleteBackward {
    BOOL composing = self.markedTextRange != nil;
    NSUInteger before = self.text.length;
    [super deleteBackward];
    if (before == 0 && !composing && self.text.length == 0) {
        NCLRTextInputBackspace();
    }
}
@end

// All rectangles here are in the game view's coordinate space. A guide can
// briefly cover the whole view during layout, or just the home indicator
// when a floating keyboard leaves an iPad window.
static CGRect NCLRKeyboardInView(CGRect bounds, UIEdgeInsets safe, CGRect keyboard,
                                 CGRect guide, BOOL *followingFloatingGuide) {
    CGFloat ceilingY = CGRectGetMinY(bounds) + safe.top;
    CGFloat floorY = CGRectGetMaxY(bounds) - safe.bottom;
    CGFloat width = CGRectGetWidth(bounds) - safe.left - safe.right;
    CGRect frame = CGRectIntersection(bounds, keyboard);
    CGRect live = CGRectIntersection(bounds, guide);
    // Reject full-height placeholders from either source, but allow a real
    // floating keyboard at the top when it leaves usable space below.
    BOOL hasFrame = !CGRectIsEmpty(frame) && CGRectGetMinY(frame) < floorY
        && (CGRectGetMinY(frame) > ceilingY + 1 || CGRectGetMaxY(frame) < floorY - 1);
    BOOL hasGuide = !CGRectIsEmpty(live) && CGRectGetMinY(live) < floorY
        && (CGRectGetMinY(live) > ceilingY + 1 || CGRectGetMaxY(live) < floorY - 1);
    // A full-width docked frame from UIKit wins over an unlaid-out guide.
    if (hasFrame && CGRectGetWidth(frame) >= width - 1 && CGRectGetMaxY(frame) >= floorY - 1) {
        *followingFloatingGuide = NO;
        return frame;
    }
    if (hasGuide && (CGRectGetWidth(live) < width - 1 || CGRectGetMaxY(live) < floorY - 1)) {
        *followingFloatingGuide = YES;
        return live;
    }
    if (*followingFloatingGuide && !hasGuide) return CGRectNull;
    if (hasFrame) return frame;
    return hasGuide ? live : CGRectNull;
}

@interface NCLRTextInput : NSObject <UITextViewDelegate>
@property (nonatomic, strong) UITextView *textView;
@property (nonatomic, copy) NSString *lastText;
@property (nonatomic, strong) UIView *keyboardMarker;
@property (nonatomic, assign) CGRect keyboardScreenFrame;
@property (nonatomic, assign) BOOL keyboardHidden;
@property (nonatomic, assign) BOOL followingFloatingGuide;
@property (nonatomic, strong) CADisplayLink *keyboardLink;
@property (nonatomic, assign) BOOL previouslyFollowedUndockedKeyboard;
+ (instancetype)shared;
- (void)begin;
- (void)end;
@end

@implementation NCLRTextInput
- (void)stopKeyboardTracking {
    [self.keyboardLink invalidate];
    self.keyboardLink = nil;
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    for (NSString *name in @[UIKeyboardWillChangeFrameNotification, UIKeyboardDidChangeFrameNotification,
                             UIKeyboardDidShowNotification, UIKeyboardDidHideNotification]) {
        [center removeObserver:self name:name object:nil];
    }
    UIView *view = self.keyboardMarker.superview;
    view.keyboardLayoutGuide.followsUndockedKeyboard = self.previouslyFollowedUndockedKeyboard;
    [self.keyboardMarker removeFromSuperview];
    self.keyboardMarker = nil;
    self.keyboardScreenFrame = CGRectNull;
    self.keyboardHidden = NO;
    self.followingFloatingGuide = NO;
    horizon_ios_set_keyboard_layout(0, 0, 0, 0, 0, 0);
}

- (void)keyboardFrameChanged:(NSNotification *)note {
    UIWindow *window = self.keyboardMarker.window;
    if (!window || ([note.object isKindOfClass:UIScreen.class] && note.object != window.windowScene.screen)) return;
    self.keyboardHidden = [note.name isEqualToString:UIKeyboardDidHideNotification];
    NSValue *frame = note.userInfo[UIKeyboardFrameEndUserInfoKey];
    self.keyboardScreenFrame = self.keyboardHidden || !frame ? CGRectNull : frame.CGRectValue;
    // A will-change notification contains the destination, not the current
    // animation frame. Let the next display tick sample it after layout.
    self.followingFloatingGuide = NO;
    if (self.keyboardHidden) [self trackKeyboard:self.keyboardLink];
}

- (void)trackKeyboard:(CADisplayLink *)link {
    UIView *marker = self.keyboardMarker;
    UIView *view = marker.superview;
    UIWindow *window = view.window;
    if (!window) {
        [self stopKeyboardTracking];
        return;
    }
    CGRect bounds = view.bounds;
    if (CGRectIsEmpty(bounds)) return;
    UIEdgeInsets safe = view.safeAreaInsets;
    // Convert UIKit points to fractions of the drawable, independent of GUI scale.
    CGFloat width = CGRectGetWidth(bounds);
    CGFloat left = safe.left / width;
    CGFloat right = safe.right / width;
    CGRect visible = CGRectNull;
    if (!self.keyboardHidden) {
        // Reconvert on each tick: the window can move under a stationary
        // keyboard in Split View or Stage Manager.
        CGRect keyboard = CGRectNull;
        if (!CGRectIsNull(self.keyboardScreenFrame)) {
            keyboard = [view convertRect:self.keyboardScreenFrame
                      fromCoordinateSpace:window.windowScene.screen.coordinateSpace];
        }
        CGRect guide = view.keyboardLayoutGuide.layoutFrame;
        BOOL following = self.followingFloatingGuide;
        visible = NCLRKeyboardInView(bounds, safe, keyboard, guide, &following);
        self.followingFloatingGuide = following;

        // Follow the animation only when its destination matches the chosen
        // frame. Track both edges so a floating keyboard can pass above chat.
        CALayer *animated = marker.layer.presentationLayer;
        BOOL hiding = CGRectIsEmpty(visible) && CGRectGetMinY(guide) >= CGRectGetMaxY(bounds) - safe.bottom;
        if (animated && marker.layer.animationKeys.count &&
            (hiding || (!CGRectIsEmpty(visible) &&
             fabs(CGRectGetMinY(marker.frame) - CGRectGetMinY(visible)) < 1 &&
             fabs(CGRectGetMaxY(marker.frame) - CGRectGetMaxY(visible)) < 1))) {
            CGRect moving = animated.frame;
            if (CGRectGetMinY(moving) > CGRectGetMinY(bounds) + safe.top) {
                visible = CGRectIntersection(bounds, moving);
            }
        }
    }
    CGFloat origin = CGRectGetMinY(bounds);
    CGFloat height = CGRectGetHeight(bounds);
    if (CGRectIsEmpty(visible) || CGRectGetMinY(visible) >= CGRectGetMaxY(bounds) - safe.bottom) {
        if (!self.textView.window) [self stopKeyboardTracking];
        else horizon_ios_set_keyboard_layout(0, 0, 0, 0, left, right);
        return;
    }
    horizon_ios_set_keyboard_layout((CGRectGetMinY(visible) - origin) / height,
                                    (CGRectGetMaxY(visible) - origin) / height,
                                    safe.top / height, safe.bottom / height, left, right);
}

- (void)startKeyboardTracking:(UIWindow *)window {
    UIView *view = window.rootViewController.viewIfLoaded ?: window;
    if (self.keyboardMarker.superview == view) return;
    [self stopKeyboardTracking];
    UIView *marker = [[UIView alloc] initWithFrame:CGRectMake(0, CGRectGetMaxY(view.bounds), 1, 1)];
    marker.userInteractionEnabled = NO;
    marker.translatesAutoresizingMaskIntoConstraints = NO;
    [view addSubview:marker];
    self.keyboardMarker = marker;
    self.previouslyFollowedUndockedKeyboard = view.keyboardLayoutGuide.followsUndockedKeyboard;
    view.keyboardLayoutGuide.followsUndockedKeyboard = YES;
    [NSLayoutConstraint activateConstraints:@[
        [marker.topAnchor constraintEqualToAnchor:view.keyboardLayoutGuide.topAnchor],
        [marker.leadingAnchor constraintEqualToAnchor:view.leadingAnchor],
        [marker.widthAnchor constraintEqualToConstant:1],
        [marker.bottomAnchor constraintEqualToAnchor:view.keyboardLayoutGuide.bottomAnchor],
    ]];
    for (NSString *name in @[UIKeyboardWillChangeFrameNotification, UIKeyboardDidChangeFrameNotification,
                             UIKeyboardDidShowNotification, UIKeyboardDidHideNotification]) {
        [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(keyboardFrameChanged:) name:name object:nil];
    }
    self.keyboardLink = [CADisplayLink displayLinkWithTarget:self selector:@selector(trackKeyboard:)];
    [self.keyboardLink addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
    [self trackKeyboard:self.keyboardLink];
}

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
        UITextView *view = [[NCLRTextInputView alloc] initWithFrame:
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
    [self startKeyboardTracking:window];
    [self.textView becomeFirstResponder];
}

- (void)end {
    if (!self.textView.window) return;
    [self.textView resignFirstResponder];
    [self.textView removeFromSuperview];
    // Follow dismissal to the bottom. Bound tracking if another responder
    // takes over the keyboard without a hide animation.
    CADisplayLink *link = self.keyboardLink;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        if (self.keyboardLink == link && !self.textView.window) [self stopKeyboardTracking];
    });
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
    NCLRTextInputBackspace();
}
@end

static void NCLRTextInputBeginHook(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        NCLRHardwareInput.shared.imeActive = YES;
        [NCLRHardwareInput.shared refreshPointerLock];
        [[NCLRTextInput shared] begin];
        // The keyboard's text view must get its own taps: drop the touch
        // overlay while the IME is up, restore it when the IME closes.
        [NCLRHardwareInput.shared setTouchOverlayEnabled:NO];
    });
}

static void NCLRTextInputEndHook(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        [[NCLRTextInput shared] end];
        [NCLRHardwareInput.shared setTouchOverlayEnabled:YES];
        NCLRHardwareInput.shared.imeActive = NO;
        [NCLRHardwareInput.shared refreshPointerLock];
    });
}

// One file may hold the mod's whole bulk-data allowance (128 MiB).
static const unsigned long long NCLRDataFileMaxBytes = 128ULL << 20;

// Opt in with pick_data_files(mod_id, &["nclrimagepng".into()]).
// Read nclr-image.png only after Done { copied: 1 }. Existing extension
// lists keep their original byte-for-byte copy semantics.
static BOOL NCLRImportImagePNG(NSURL *url, NSString *directory) {
    NSFileManager *fm = NSFileManager.defaultManager;
    NSDictionary *attrs = [fm attributesOfItemAtPath:url.path error:nil];
    if (!url.isFileURL || ![attrs.fileType isEqualToString:NSFileTypeRegular] ||
        !attrs.fileSize || attrs.fileSize > NCLRDataFileMaxBytes) return NO;

    NSDictionary *options = @{(__bridge NSString *)kCGImageSourceShouldCache: @NO};
    CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)url,
                                                         (__bridge CFDictionaryRef)options);
    if (!source) return NO;
    NSDictionary *props = CGImageSourceGetCount(source) ?
        CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source, 0, NULL)) : nil;
    uint64_t w = [props[(__bridge NSString *)kCGImagePropertyPixelWidth] unsignedLongLongValue];
    uint64_t h = [props[(__bridge NSString *)kCGImagePropertyPixelHeight] unsignedLongLongValue];
    if (!w || !h || w > 32768 || h > 32768 || w * h > 100000000ULL) {
        CFRelease(source);
        return NO;
    }
    // Decode the first frame at display size, applying EXIF rotation before export.
    NSDictionary *thumb = @{
        (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
        (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
        (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @2048,
        (__bridge NSString *)kCGImageSourceShouldCacheImmediately: @YES
    };
    CGImageRef image = CGImageSourceCreateThumbnailAtIndex(source, 0, (__bridge CFDictionaryRef)thumb);
    BOOL complete = CGImageSourceGetStatusAtIndex(source, 0) == kCGImageStatusComplete;
    CFRelease(source);
    if (!image) return NO;
    if (!complete || CGImageGetWidth(image) > 2048 || CGImageGetHeight(image) > 2048 ||
        ![fm createDirectoryAtPath:directory withIntermediateDirectories:YES attributes:nil error:nil]) {
        CGImageRelease(image);
        return NO;
    }
    NSString *path = [directory stringByAppendingPathComponent:@"nclr-image.png"];
    NSString *tmp = [directory stringByAppendingPathComponent:
        [@".nclr-image-" stringByAppendingString:NSUUID.UUID.UUIDString]];
    CGImageDestinationRef sink = CGImageDestinationCreateWithURL(
        (__bridge CFURLRef)[NSURL fileURLWithPath:tmp], (__bridge CFStringRef)UTTypePNG.identifier, 1, NULL);
    BOOL ok = NO;
    if (sink) {
        CGImageDestinationAddImage(sink, image, NULL);
        ok = CGImageDestinationFinalize(sink);
        CFRelease(sink);
    }
    CGImageRelease(image);
    unsigned long long size = [fm attributesOfItemAtPath:tmp error:nil].fileSize;
    if (ok && size && size <= (24ULL << 20) &&
        rename(tmp.fileSystemRepresentation, path.fileSystemRepresentation) == 0) return YES;
    [fm removeItemAtPath:tmp error:nil];
    return NO;
}

/// Presents the system file picker for a client mod's `ClientHost::pick_data_files` request
/// and copies the chosen files into the mod's `data_files()` directory.
// A folder import publishes one complete package, never a partially copied tree.
static BOOL NCLRImportModelFolder(NSURL *url, NSString *destination) {
    NSFileManager *fm = NSFileManager.defaultManager;
    NSString *root = url.path;
    NSString *name = url.lastPathComponent;
    if (!url.isFileURL || !name.length || [name hasPrefix:@"."] ||
        ![[fm attributesOfItemAtPath:root error:nil].fileType isEqual:NSFileTypeDirectory]) return NO;
    NSString *sourcePrefix = [root.stringByResolvingSymlinksInPath stringByAppendingString:@"/"];
    NSString *destPrefix = [destination.stringByResolvingSymlinksInPath stringByAppendingString:@"/"];
    if ([destPrefix hasPrefix:sourcePrefix] ||
        ![[fm attributesOfItemAtPath:destination error:nil].fileType isEqual:NSFileTypeDirectory]) return NO;
    NSString *manifest = [root stringByAppendingPathComponent:@"ysm.json"];
    NSDictionary *info = [fm attributesOfItemAtPath:manifest error:nil];
    if (![info.fileType isEqual:NSFileTypeRegular] || info.fileSize > 262144) return NO;
    NSDictionary *json = [NSJSONSerialization JSONObjectWithData:
        ([NSData dataWithContentsOfFile:manifest] ?: NSData.data) options:0 error:nil];
    if (![json isKindOfClass:NSDictionary.class] || ![json[@"files"] isKindOfClass:NSDictionary.class]) return NO;
    NSString *models = [destination stringByAppendingPathComponent:@"models"];
    if (![fm createDirectoryAtPath:models withIntermediateDirectories:YES attributes:nil error:nil] ||
        ![[fm attributesOfItemAtPath:models error:nil].fileType isEqual:NSFileTypeDirectory]) return NO;
    NSString *stage = [destination stringByAppendingPathComponent:
        [@".nclr-pack-" stringByAppendingString:NSUUID.UUID.UUIDString]];
    if (![fm createDirectoryAtPath:stage withIntermediateDirectories:NO attributes:nil error:nil]) return NO;
    BOOL published = NO;
    @try {
        NSMutableArray<NSString *> *dirs = [NSMutableArray arrayWithObject:@""];
        NSUInteger count = 0;
        unsigned long long bytes = 0;
        while (dirs.count) {
            NSString *dir = dirs.lastObject;
            [dirs removeLastObject];
            NSArray *entries = [fm contentsOfDirectoryAtPath:[root stringByAppendingPathComponent:dir] error:nil];
            if (!entries || entries.count > 4096 - count) return NO;
            for (NSString *leaf in entries) {
                count++;
                NSString *relative = [dir stringByAppendingPathComponent:leaf];
                if (relative.pathComponents.count > 32 || [leaf containsString:@"\\"] ||
                    [leaf containsString:@":"] || [leaf isEqual:@"."] || [leaf isEqual:@".."]) return NO;
                NSString *src = [root stringByAppendingPathComponent:relative];
                NSString *dst = [stage stringByAppendingPathComponent:relative];
                NSDictionary *attr = [fm attributesOfItemAtPath:src error:nil];
                if ([attr.fileType isEqual:NSFileTypeDirectory]) {
                    if (![fm createDirectoryAtPath:dst withIntermediateDirectories:NO attributes:nil error:nil]) return NO;
                    [dirs addObject:relative];
                } else {
                    if (![attr.fileType isEqual:NSFileTypeRegular] ||
                        attr.fileSize > NCLRDataFileMaxBytes - bytes) return NO;
                    bytes += attr.fileSize;
                    if (![fm copyItemAtPath:src toPath:dst error:nil]) return NO;
                    NSDictionary *copy = [fm attributesOfItemAtPath:dst error:nil];
                    if (![copy.fileType isEqual:NSFileTypeRegular] || copy.fileSize != attr.fileSize) return NO;
                }
            }
        }
        NSString *target = [models stringByAppendingPathComponent:name];
        if ([fm fileExistsAtPath:target]) {
            target = [target stringByAppendingFormat:@"-%@", NSUUID.UUID.UUIDString];
        }
        published = [fm moveItemAtPath:stage toPath:target error:nil];
    } @finally {
        if (!published) [fm removeItemAtPath:stage error:nil];
    }
    return published;
}


@interface NCLRDataFilePicker : NSObject <UIDocumentPickerDelegate>
@property (nonatomic, assign) uint64_t request;
@property (nonatomic, copy) NSString *destination;
@property (nonatomic, copy) NSArray<NSString *> *extensions;
+ (instancetype)shared;
- (void)presentForRequest:(uint64_t)request
              destination:(NSString *)destination
               extensions:(NSArray<NSString *> *)extensions;
@end

@implementation NCLRDataFilePicker

+ (instancetype)shared {
    static NCLRDataFilePicker *picker;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ picker = [[NCLRDataFilePicker alloc] init]; });
    return picker;
}

- (void)presentForRequest:(uint64_t)request
              destination:(NSString *)destination
               extensions:(NSArray<NSString *> *)extensions {
    // The game runs in winit's own window; the launcher window may be hidden.
    UIViewController *presenter = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (window.hidden || window.alpha < 0.01 || !window.rootViewController) continue;
            if (window.isKeyWindow) {
                presenter = window.rootViewController;
                break;
            }
            if (!presenter) presenter = window.rootViewController;
        }
        if (presenter) break;
    }
    while (presenter.presentedViewController) presenter = presenter.presentedViewController;
    if (!presenter) {
        NCLRLog(@"file picker: no window to present from");
        horizon_ios_file_picker_done(request, -1);
        return;
    }
    NSMutableArray<UTType *> *types = [NSMutableArray array];
    BOOL folder = [extensions isEqualToArray:@[@"ysmfolder"]];
    BOOL imagePNG = [extensions isEqualToArray:@[@"nclrimagepng"]];
    if (imagePNG) [types addObject:UTTypeImage];
    if (folder) [types addObject:UTTypeFolder];
    for (NSString *extension in extensions) {
        if (folder || imagePNG) break;
        UTType *type = [UTType typeWithFilenameExtension:extension];
        if (type) [types addObject:type];
    }
    if (types.count == 0) [types addObject:UTTypeData];
    self.request = request;
    self.destination = destination;
    self.extensions = extensions;
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initForOpeningContentTypes:types asCopy:!folder];
    picker.delegate = self;
    picker.allowsMultipleSelection = !folder && !imagePNG;
    // The touch overlay sits above the game window and would take the picker's taps.
    [NCLRHardwareInput.shared setTouchOverlayEnabled:NO];
    NCLRLog(@"file picker: request %llu types=%lu destination=%@",
            (unsigned long long)request, (unsigned long)types.count, destination);
    [presenter presentViewController:picker animated:YES completion:nil];
}

- (void)finishWithURLs:(NSArray<NSURL *> *)urls {
    uint64_t request = self.request;
    NSString *destination = self.destination;
    NSArray<NSString *> *extensions = self.extensions ?: @[];
    if ([extensions isEqualToArray:@[@"nclrimagepng"]] && urls.count && destination.length) {
        NSURL *url = urls.firstObject;
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
            @autoreleasepool {
                BOOL scope = [url startAccessingSecurityScopedResource];
                __block BOOL ok = NO;
                NSFileCoordinator *reader = [[NSFileCoordinator alloc] initWithFilePresenter:nil];
                [reader coordinateReadingItemAtURL:url options:0 error:nil byAccessor:^(NSURL *local) {
                    ok = NCLRImportImagePNG(local, destination);
                }];
                if (scope) [url stopAccessingSecurityScopedResource];
                dispatch_async(dispatch_get_main_queue(), ^{
                    [NCLRHardwareInput.shared setTouchOverlayEnabled:YES];
                    horizon_ios_file_picker_done(request, ok ? 1 : -1);
                });
            }
        });
        return;
    }
    if ([extensions isEqualToArray:@[@"ysmfolder"]] && urls.count && destination.length) {
        NSURL *folder = urls.firstObject;
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            BOOL scope = [folder startAccessingSecurityScopedResource];
            __block BOOL ok = NO;
            NSFileCoordinator *coordinator = [[NSFileCoordinator alloc] initWithFilePresenter:nil];
            [coordinator coordinateReadingItemAtURL:folder options:0 error:nil byAccessor:^(NSURL *local) {
                ok = NCLRImportModelFolder(local, destination);
            }];
            if (scope) [folder stopAccessingSecurityScopedResource];
            dispatch_async(dispatch_get_main_queue(), ^{
                [NCLRHardwareInput.shared setTouchOverlayEnabled:YES];
                horizon_ios_file_picker_done(request, ok ? 1 : -1);
            });
        });
        return;
    }
    int32_t copied = 0;
    if (urls.count > 0 && destination.length > 0) {
        NSFileManager *files = NSFileManager.defaultManager;
        [files createDirectoryAtPath:destination withIntermediateDirectories:YES attributes:nil error:nil];
        for (NSURL *url in urls) {
            BOOL scoped = [url startAccessingSecurityScopedResource];
            NSString *name = url.lastPathComponent;
            NSString *extension = name.pathExtension.lowercaseString;
            BOOL allowed = name.length > 0 && ![name containsString:@"/"] &&
                (extensions.count == 0 || [extensions containsObject:extension]);
            if (allowed) {
                NSDictionary *source = [files attributesOfItemAtPath:url.path error:nil];
                if (![source.fileType isEqualToString:NSFileTypeRegular] ||
                    source.fileSize > NCLRDataFileMaxBytes) {
                    NCLRLog(@"file picker: skipping unreadable, non-regular or oversized file %@", name);
                } else {
                    // Stage on the same volume so failed imports leave the previous model intact.
                    NSString *target = [destination stringByAppendingPathComponent:name];
                    NSString *temp = [destination stringByAppendingPathComponent:
                        [@".nclr-import-" stringByAppendingString:NSUUID.UUID.UUIDString]];
                    NSError *error = nil;
                    if ([files copyItemAtPath:url.path toPath:temp error:&error]) {
                        NSDictionary *staged = [files attributesOfItemAtPath:temp error:&error];
                        if ([staged.fileType isEqualToString:NSFileTypeRegular] &&
                            staged.fileSize == source.fileSize &&
                            rename(temp.fileSystemRepresentation, target.fileSystemRepresentation) == 0) {
                            copied += 1;
                        } else {
                            NCLRLog(@"file picker: could not validate or replace %@", name);
                            [files removeItemAtPath:temp error:nil];
                        }
                    } else {
                        NCLRLog(@"file picker: copying %@ failed: %@", name, error.localizedDescription);
                    }
                }
            }
            if (scoped) [url stopAccessingSecurityScopedResource];
        }
    }
    [NCLRHardwareInput.shared setTouchOverlayEnabled:YES];
    NCLRLog(@"file picker: request %llu copied=%d of %lu", (unsigned long long)request, copied,
            (unsigned long)urls.count);
    horizon_ios_file_picker_done(request, copied);
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller
    didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    [self finishWithURLs:urls];
}

- (void)documentPickerWasCancelled:(UIDocumentPickerViewController *)controller {
    [self finishWithURLs:@[]];
}
@end

static void NCLRFilePickerHook(uint64_t request, const char *destination, const char *extensions) {
    NSString *dest = destination ? [NSString stringWithUTF8String:destination] : nil;
    NSString *list = extensions ? [NSString stringWithUTF8String:extensions] : nil;
    if (!dest || !list) {
        horizon_ios_file_picker_done(request, -1);
        return;
    }
    NSArray<NSString *> *parts = [list componentsSeparatedByString:@","];
    NSMutableArray<NSString *> *wanted = [NSMutableArray array];
    for (NSString *part in parts) {
        if (part.length > 0) [wanted addObject:part.lowercaseString];
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        [[NCLRDataFilePicker shared] presentForRequest:request destination:dest extensions:wanted];
    });
}

@implementation NCLRAppDelegate
- (UIInterfaceOrientationMask)application:(UIApplication *)application supportedInterfaceOrientationsForWindow:(UIWindow *)window {
    UIViewController *root = window.rootViewController;
    return [root isKindOfClass:NCLRRootController.class] ? root.supportedInterfaceOrientations : UIInterfaceOrientationMaskLandscape;
}

- (BOOL)application:(UIApplication *)application
    didFinishLaunchingWithOptions:(NSDictionary *)launchOptions {
    [NCLRSemanticReview clearAbandonedActivities];
    NSString *cache = NSSearchPathForDirectoriesInDomains(NSCachesDirectory, NSUserDomainMask, YES).firstObject;
    NSString *marker = [cache stringByAppendingPathComponent:@"nclr-game-pressure"];
    if (marker.length && strlcpy(NCLRPressurePath, marker.fileSystemRepresentation,
                                 sizeof NCLRPressurePath) < sizeof NCLRPressurePath) {
        NCLRPressureMarked = access(NCLRPressurePath, F_OK) == 0;
        NCLRPreviousMemoryExit = NCLRPressureMarked;
    } else {
        NCLRPressurePath[0] = 0;
    }
    atexit(NCLRClearPressureOnExit);
    NCLRInstallCrashHandlers();
    // Build marker: proves which build is installed (the touch-bridge test
    // builds print this; older builds do not).
    NSOperatingSystemVersion os = NSProcessInfo.processInfo.operatingSystemVersion;
    NCLRLog(@"nclr build: legacy touch diagnostics %@", [NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleVersion"]);
    NCLRLog(@"nclr build: input profiles iOS %ld.%ld.%ld (route=%ld)",
            (long)os.majorVersion, (long)os.minorVersion, (long)os.patchVersion,
            (long)NCLRCurrentInputRoute());
    NCLRLog(@"launch iOS %@ model %@", UIDevice.currentDevice.systemVersion,
            UIDevice.currentDevice.model);
    NCLRLaunchMemory baseline = NCLRLaunchMemoryNow();
    NCLRLog(@"memory baseline: footprint=%.1fMB resident=%.1fMB available=%.1fMB physical=%.0fMB",
            baseline.footprint_mb, baseline.resident_mb, baseline.available_mb,
            (double)NSProcessInfo.processInfo.physicalMemory / (1024.0 * 1024.0));
    [NCLRHardwareInput.shared startMouseObservation];
    horizon_ios_set_text_input_hooks(NCLRTextInputBeginHook, NCLRTextInputEndHook);
    horizon_ios_set_file_picker_hook(NCLRFilePickerHook);
    // A call, Siri or keyboard dictation interrupts the mixable session and stops the
    // engine's output; a route change or a media-services reset does the same. Each
    // recovery re-arms the category and asks the engine to open its stream again,
    // without taking Apple Music or a picture-in-picture player down.
    [NSNotificationCenter.defaultCenter addObserver:self
                                           selector:@selector(audioSessionInterrupted:)
                                               name:AVAudioSessionInterruptionNotification
                                             object:nil];
    [NSNotificationCenter.defaultCenter addObserver:self
                                           selector:@selector(audioRouteChanged:)
                                               name:AVAudioSessionRouteChangeNotification
                                             object:nil];
    [NSNotificationCenter.defaultCenter addObserver:self
                                           selector:@selector(audioMediaServicesReset:)
                                               name:AVAudioSessionMediaServicesWereResetNotification
                                             object:nil];
    (void)NCLRStore.shared; // Resolve the selected instance before reading any controller preferences.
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

- (void)applicationDidReceiveMemoryWarning:(UIApplication *)application {
    (void)application;
    NCLRSamplePressure(true);
    atomic_fetch_add_explicit(&NCLRLaunchProbeWarnings, 1u, memory_order_relaxed);
    NCLRLaunchMemory memory = NCLRLaunchMemoryNow();
    NCLRLog(@"memory warning: footprint=%.1fMB resident=%.1fMB available=%.1fMB",
            memory.footprint_mb, memory.resident_mb, memory.available_mb);
}

- (void)application:(UIApplication *)application
    handleEventsForBackgroundURLSession:(NSString *)identifier
                      completionHandler:(void (^)(void))completionHandler {
    if ([identifier isEqualToString:@"dev.zrxmaxlnx.nclr.resource-downloads"]) {
        [NCLRDownloadCenterController handleBackgroundSessionEvents:identifier
                                                  completionHandler:completionHandler];
    } else {
        completionHandler();
    }
}

- (void)audioSessionInterrupted:(NSNotification *)note {
    if (!NCLRGameAudioActive) return;
    NSNumber *type = note.userInfo[AVAudioSessionInterruptionTypeKey];
    if (type.unsignedIntegerValue != AVAudioSessionInterruptionTypeEnded) return;
    // Dictation and some calls end the interruption without the ShouldResume
    // option, and the session still has to be re-armed or the game stays silent.
    NCLRRecoverGameAudio(@"the interruption");
}

- (void)audioRouteChanged:(NSNotification *)note {
    if (!NCLRGameAudioActive) return;
    NSNumber *reason = note.userInfo[AVAudioSessionRouteChangeReasonKey];
    if (reason.unsignedIntegerValue != AVAudioSessionRouteChangeReasonOldDeviceUnavailable) return;
    NCLRRecoverGameAudio(@"losing the output route");
}

- (void)audioMediaServicesReset:(NSNotification *)note {
    (void)note;
    if (!NCLRGameAudioActive) return;
    // AirPods picking another device, a headset unplugged mid-call: the media
    // server restarted and every audio object the engine held is gone.
    NCLRRecoverGameAudio(@"a media-services reset");
}
@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        NCLRGameBackgroundTask = UIBackgroundTaskInvalid;
        // The launcher owns UIApplicationMain. The engine is started later,
        // from launchTapped, through patched winit's late-start path.
        return UIApplicationMain(argc, argv, NSStringFromClass(NCLRApplication.class),
                                 NSStringFromClass(NCLRAppDelegate.class));
    }
}
