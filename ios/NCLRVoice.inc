#import <AudioToolbox/AudioToolbox.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
extern bool nclr_voice_live(uint64_t);
extern void nclr_voice_denied(uint64_t);
static AudioQueueRef svcIn, svcOut;
static uint64_t svcToken;
static id svcObserver;
static _Atomic bool svcRunning, svcTalking;
// Two bounded single-producer, single-consumer rings. Never wait on the audio
// callback.
typedef struct {
  _Atomic unsigned w, r;
  int16_t frame[4][1920];
} SvcRing;
static SvcRing svcMic, svcSpeaker;
static void svcPush(SvcRing *q, const int16_t *p) {
  unsigned w = atomic_load(&q->w);
  if (w - atomic_load(&q->r) >= 4)
    return;
  memcpy(q->frame[w % 4], p, q == &svcSpeaker ? 3840 : 1920);
  atomic_store(&q->w, w + 1);
}
static bool svcPop(SvcRing *q, int16_t *p) {
  unsigned r = atomic_load(&q->r);
  if (r == atomic_load(&q->w))
    return false;
  memcpy(p, q->frame[r % 4], q == &svcSpeaker ? 3840 : 1920);
  atomic_store(&q->r, r + 1);
  return true;
}
static void svcRecord(void *u, AudioQueueRef q, AudioQueueBufferRef b,
                      const AudioTimeStamp *t, UInt32 n,
                      const AudioStreamPacketDescription *d) {
  if (!atomic_load(&svcRunning))
    return;
  if (atomic_load(&svcTalking) && b->mAudioDataByteSize == 1920)
    svcPush(&svcMic, b->mAudioData);
  AudioQueueEnqueueBuffer(q, b, 0, NULL);
}
static void svcPlay(void *u, AudioQueueRef q, AudioQueueBufferRef b) {
  if (!atomic_load(&svcRunning))
    return;
  if (!svcPop(&svcSpeaker, b->mAudioData))
    memset(b->mAudioData, 0, 3840);
  b->mAudioDataByteSize = 3840;
  AudioQueueEnqueueBuffer(q, b, 0, NULL);
}
bool svc_pcm(const int16_t *out, int16_t *input, bool ptt) {
  if (!atomic_load(&svcRunning))
    return false;
  svcPush(&svcSpeaker, out);
  bool prev = atomic_exchange(&svcTalking, ptt);
  if (!ptt || !prev) {
    atomic_store(&svcMic.r, atomic_load(&svcMic.w));
    return false;
  }
  return svcPop(&svcMic, input);
}
// Built-in speaker uses Apple's duplex voice processor for echo cancellation
// and noise suppression. Headphones keep the full stereo mix.
static AudioUnit svcUnit;
static id svcRouteObserver, svcInterruptObserver;
static int16_t svcCaptureScratch[4096], svcCaptureFrame[960],
    svcPlaybackFrame[1920];
static unsigned svcRecorded, svcPlayed;
static OSStatus svcInput(void *ctx, AudioUnitRenderActionFlags *flags,
                         const AudioTimeStamp *stamp, UInt32 bus, UInt32 n,
                         AudioBufferList *unused) {
  if (n > 4096 || !atomic_load(&svcRunning))
    return noErr;
  AudioBufferList list = {1, {{1, n * 2, svcCaptureScratch}}};
  OSStatus err = AudioUnitRender(svcUnit, flags, stamp, 1, n, &list);
  if (err != noErr)
    return err;
  if (!atomic_load(&svcTalking)) {
    svcRecorded = 0;
    return noErr;
  }
  for (UInt32 i = 0; i < n; ++i) {
    svcCaptureFrame[svcRecorded++] = svcCaptureScratch[i];
    if (svcRecorded == 960) {
      svcPush(&svcMic, svcCaptureFrame);
      svcRecorded = 0;
    }
  }
  return noErr;
}
static OSStatus svcOutput(void *ctx, AudioUnitRenderActionFlags *flags,
                          const AudioTimeStamp *stamp, UInt32 bus, UInt32 n,
                          AudioBufferList *out) {
  if (!out || out->mNumberBuffers < 1 || !out->mBuffers[0].mData)
    return noErr;
  int16_t *p = out->mBuffers[0].mData;
  for (UInt32 i = 0; i < n; i++) {
    if (svcPlayed == 960) {
      if (!svcPop(&svcSpeaker, svcPlaybackFrame)) {
        memset(p + i, 0, (n - i) * 2);
        break;
      }
      svcPlayed = 0;
    }
    p[i] = (svcPlaybackFrame[2 * svcPlayed] +
            svcPlaybackFrame[2 * svcPlayed + 1]) /
           2;
    svcPlayed++;
  }
  return noErr;
}
static void svcDisposeUnit(void) {
  if (svcUnit) {
    AudioOutputUnitStop(svcUnit);
    AudioUnitUninitialize(svcUnit);
    AudioComponentInstanceDispose(svcUnit);
    svcUnit = NULL;
  }
}
static bool svcStartDuplex(AudioStreamBasicDescription fmt) {
  AudioComponentDescription desc = {kAudioUnitType_Output,
                                    kAudioUnitSubType_VoiceProcessingIO,
                                    kAudioUnitManufacturer_Apple, 0, 0};
  AudioComponent c = AudioComponentFindNext(NULL, &desc);
  if (!c || AudioComponentInstanceNew(c, &svcUnit))
    return false;
  UInt32 one = 1;
  AURenderCallbackStruct capture = {svcInput, NULL}, play = {svcOutput, NULL};
  svcRecorded = 0;
  svcPlayed = 960;
  if (AudioUnitSetProperty(svcUnit, kAudioOutputUnitProperty_EnableIO,
                           kAudioUnitScope_Input, 1, &one, sizeof one) ||
      AudioUnitSetProperty(svcUnit, kAudioUnitProperty_StreamFormat,
                           kAudioUnitScope_Output, 1, &fmt, sizeof fmt) ||
      AudioUnitSetProperty(svcUnit, kAudioUnitProperty_StreamFormat,
                           kAudioUnitScope_Input, 0, &fmt, sizeof fmt) ||
      AudioUnitSetProperty(svcUnit, kAudioOutputUnitProperty_SetInputCallback,
                           kAudioUnitScope_Global, 1, &capture,
                           sizeof capture) ||
      AudioUnitSetProperty(svcUnit, kAudioUnitProperty_SetRenderCallback,
                           kAudioUnitScope_Input, 0, &play, sizeof play) ||
      AudioUnitInitialize(svcUnit))
    return false;
  atomic_store(&svcRunning, true);
  return AudioOutputUnitStart(svcUnit) == noErr;
}
static void svcHardwareStop(void) {
  atomic_store(&svcRunning, false);
  atomic_store(&svcTalking, false);
  svcDisposeUnit();
  if (svcIn) {
    AudioQueueDispose(svcIn, true);
    svcIn = NULL;
  }
  if (svcOut) {
    AudioQueueDispose(svcOut, true);
    svcOut = NULL;
  }
}

static void svcStop(void) {
  svcHardwareStop();
  for (id ob in @[
         svcObserver ?: NSNull.null, svcRouteObserver ?: NSNull.null,
         svcInterruptObserver ?: NSNull.null
       ])
    if (ob != NSNull.null)
      [NSNotificationCenter.defaultCenter removeObserver:ob];
  svcObserver = nil;
  svcRouteObserver = nil;
  svcInterruptObserver = nil;
  if (svcToken) {
    [AVAudioSession.sharedInstance
        setCategory:AVAudioSessionCategoryPlayback
        withOptions:AVAudioSessionCategoryOptionMixWithOthers
              error:NULL];
    svcToken = 0;
  }
}
static bool svcStartQueues(void) {
  AVAudioSession *a = AVAudioSession.sharedInstance;
  if (![a.category isEqualToString:AVAudioSessionCategoryPlayAndRecord] &&
      ![a setCategory:AVAudioSessionCategoryPlayAndRecord
          withOptions:(AVAudioSessionCategoryOptionDefaultToSpeaker |
                       AVAudioSessionCategoryOptionAllowBluetooth |
                       AVAudioSessionCategoryOptionMixWithOthers)
                error:NULL])
    return false;
  [a setPreferredIOBufferDuration:0.01 error:NULL];
  if (![a setActive:YES error:NULL])
    return false;
  AudioStreamBasicDescription fmt = {48000,
                                     kAudioFormatLinearPCM,
                                     kLinearPCMFormatFlagIsSignedInteger |
                                         kLinearPCMFormatFlagIsPacked,
                                     2,
                                     1,
                                     2,
                                     1,
                                     16,
                                     0};
  atomic_store(&svcSpeaker.r, atomic_load(&svcSpeaker.w));
  atomic_store(&svcMic.r, atomic_load(&svcMic.w));
  for (AVAudioSessionPortDescription *p in a.currentRoute.outputs) {
    if ([p.portType isEqualToString:AVAudioSessionPortBuiltInSpeaker] ||
        [p.portType isEqualToString:AVAudioSessionPortBuiltInReceiver]) {
      if (svcStartDuplex(fmt))
        return true;
      atomic_store(&svcRunning, false);
      svcDisposeUnit();
      break;
    }
  }
  AudioStreamBasicDescription stereo = fmt;
  stereo.mChannelsPerFrame = 2;
  stereo.mBytesPerFrame = 4;
  stereo.mBytesPerPacket = 4;
  if (AudioQueueNewInput(&fmt, svcRecord, NULL, NULL, NULL, 0, &svcIn) ||
      AudioQueueNewOutput(&stereo, svcPlay, NULL, NULL, NULL, 0, &svcOut))
    return false;
  atomic_store(&svcSpeaker.r, atomic_load(&svcSpeaker.w));
  atomic_store(&svcMic.r, atomic_load(&svcMic.w));
  for (int i = 0; i < 2; i++) {
    AudioQueueBufferRef b;
    if (AudioQueueAllocateBuffer(svcIn, 1920, &b) ||
        AudioQueueEnqueueBuffer(svcIn, b, 0, NULL))
      return false;
    if (AudioQueueAllocateBuffer(svcOut, 3840, &b))
      return false;
    b->mAudioDataByteSize = 3840;
    memset(b->mAudioData, 0, 3840);
    if (AudioQueueEnqueueBuffer(svcOut, b, 0, NULL))
      return false;
  }
  atomic_store(&svcRunning, true);
  return AudioQueueStart(svcOut, NULL) == 0 &&
         AudioQueueStart(svcIn, NULL) == 0;
}
void svc_end(uint64_t token) {
  dispatch_async(dispatch_get_main_queue(), ^{
    if (svcToken == token)
      svcStop();
  });
}
static UIViewController *svcPresenter(void);
static void svcDisable(uint64_t token) {
  if (svcToken == token) {
    nclr_voice_denied(token);
    svcStop();
  }
}
static void svcOpen(uint64_t token, BOOL granted) {
  if (!nclr_voice_live(token))
    return;
  if (!granted || UIApplication.sharedApplication.applicationState !=
                      UIApplicationStateActive) {
    nclr_voice_denied(token);
    return;
  }
  svcToken = token;
  if (!svcStartQueues()) {
    svcDisable(token);
    return;
  }
  NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
  NSOperationQueue *main = NSOperationQueue.mainQueue;
  svcRouteObserver = [center
      addObserverForName:AVAudioSessionRouteChangeNotification
                  object:nil
                   queue:main
              usingBlock:^(NSNotification *note) {
                if (token != svcToken)
                  return;
                NSUInteger reason =
                    [note.userInfo[AVAudioSessionRouteChangeReasonKey]
                        unsignedIntegerValue];
                if (reason ==
                        AVAudioSessionRouteChangeReasonNewDeviceAvailable ||
                    reason ==
                        AVAudioSessionRouteChangeReasonOldDeviceUnavailable) {
                  svcHardwareStop();
                  if (!svcStartQueues())
                    svcDisable(token);
                }
              }];
  svcInterruptObserver =
      [center addObserverForName:AVAudioSessionInterruptionNotification
                          object:nil
                           queue:main
                      usingBlock:^(NSNotification *note) {
                        if ([note.userInfo[AVAudioSessionInterruptionTypeKey]
                                unsignedIntegerValue] ==
                            AVAudioSessionInterruptionTypeBegan)
                          svcDisable(token);
                      }];
  svcObserver =
      [center addObserverForName:UIApplicationWillResignActiveNotification
                          object:nil
                           queue:main
                      usingBlock:^(NSNotification *note) {
                        svcDisable(token);
                      }];
}
static void svcPermission(uint64_t token) {
  if (!nclr_voice_live(token))
    return;
  [AVAudioSession.sharedInstance requestRecordPermission:^(BOOL granted) {
    dispatch_async(dispatch_get_main_queue(), ^{
      svcOpen(token, granted);
    });
  }];
}
void svc_begin(uint64_t token) {
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!nclr_voice_live(token))
      return;
    svcStop();
    UIViewController *vc = svcPresenter();
    if (!vc) {
      nclr_voice_denied(token);
      return;
    }
    UIAlertController *alert = [UIAlertController
        alertControllerWithTitle:@"启用本次语音聊天？"
                         message:
                             @"开启后将采集麦克风声音。默认按住才发送，自由麦需"
                             @"要另行确认。请只为信任的模组和服务器开启。"
                  preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"取消"
                                              style:UIAlertActionStyleCancel
                                            handler:^(UIAlertAction *a) {
                                              nclr_voice_denied(token);
                                            }]];
    [alert addAction:[UIAlertAction actionWithTitle:@"启用"
                                              style:UIAlertActionStyleDefault
                                            handler:^(UIAlertAction *a) {
                                              svcPermission(token);
                                            }]];
    [vc presentViewController:alert animated:YES completion:nil];
  });
}

extern void svc_auto_confirmed(uint64_t);
extern void svc_group_result(uint64_t, const uint8_t *, const char *,
                             const char *, uint8_t);
static UIViewController *svcPresenter(void) {
  for (UIScene *s in UIApplication.sharedApplication.connectedScenes) {
    if (s.activationState != UISceneActivationStateForegroundActive ||
        ![s isKindOfClass:UIWindowScene.class])
      continue;
    for (UIWindow *w in ((UIWindowScene *)s).windows)
      if (w.isKeyWindow) {
        UIViewController *v = w.rootViewController;
        while (v.presentedViewController)
          v = v.presentedViewController;
        return [v isKindOfClass:UIAlertController.class] ? nil : v;
      }
  }
  return nil;
}
void svc_allow_auto(uint64_t token) {
  dispatch_async(dispatch_get_main_queue(), ^{
    if (token != svcToken || !nclr_voice_live(token))
      return;
    UIAlertController *a = [UIAlertController
        alertControllerWithTitle:@"开启自由麦？"
                         message:@"声音超过阈值时会自动发送给当前服务器。你可以"
                                 @"在设置中切回按住说话或静音。"
                  preferredStyle:UIAlertControllerStyleAlert];
    [a addAction:[UIAlertAction actionWithTitle:@"取消"
                                          style:UIAlertActionStyleCancel
                                        handler:nil]];
    [a addAction:[UIAlertAction actionWithTitle:@"开启"
                                          style:UIAlertActionStyleDefault
                                        handler:^(UIAlertAction *action) {
                                          if (token == svcToken)
                                            svc_auto_confirmed(token);
                                        }]];
    [svcPresenter() presentViewController:a animated:YES completion:nil];
  });
}
// A distinct, per-selection native consent for sample injection.
extern void svc_pcm_confirmed(uint64_t, uint64_t, bool);
void svc_allow_pcm(uint64_t token, uint64_t generation) {
  dispatch_async(dispatch_get_main_queue(), ^{
    UIViewController *vc = svcPresenter();
    if (token != svcToken || !nclr_voice_live(token) || !vc) {
      svc_pcm_confirmed(token, generation, false);
      return;
    }
    UIAlertController *a = [UIAlertController
        alertControllerWithTitle:@"启用自定义语音输入？"
                         message:@"模组提供的音频将代替麦克风发送给当前服务器。"
                                 @"请仅播放你有权分享的声音。可以随时停止或静音。"
                  preferredStyle:UIAlertControllerStyleAlert];
    [a addAction:[UIAlertAction actionWithTitle:@"取消"
                                          style:UIAlertActionStyleCancel
                                        handler:^(UIAlertAction *action) {
                                          svc_pcm_confirmed(token, generation, false);
                                        }]];
    [a addAction:[UIAlertAction actionWithTitle:@"启用"
                                          style:UIAlertActionStyleDefault
                                        handler:^(UIAlertAction *action) {
                                          svc_pcm_confirmed(token, generation, token == svcToken);
                                        }]];
    [vc presentViewController:a animated:YES completion:nil];
  });
}
void svc_group_prompt(uint64_t token, const uint8_t *group) {
  NSData *uuid = group ? [NSData dataWithBytes:group length:16] : nil;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (token != svcToken || !nclr_voice_live(token))
      return;
    UIAlertController *a = [UIAlertController
        alertControllerWithTitle:uuid ? @"加入群组" : @"创建群组"
                         message:@"群名与密码各限 24 个字符，请勿复用账号密码。"
                  preferredStyle:UIAlertControllerStyleAlert];
    if (!uuid)
      [a addTextFieldWithConfigurationHandler:^(UITextField *f) {
        f.placeholder = @"群组名称";
      }];
    [a addTextFieldWithConfigurationHandler:^(UITextField *f) {
      f.placeholder = uuid ? @"群组密码" : @"密码（可选）";
      f.secureTextEntry = YES;
    }];
    [a addAction:[UIAlertAction actionWithTitle:@"取消"
                                          style:UIAlertActionStyleCancel
                                        handler:nil]];
    NSArray<UITextField *> *fields = a.textFields;
    NSArray *titles =
        uuid ? @[ @"加入" ] : @[ @"普通组", @"开放组", @"隔离组" ];
    for (NSUInteger i = 0; i < titles.count; i++) {
      UIAlertAction *go = [UIAlertAction
          actionWithTitle:titles[i]
                    style:UIAlertActionStyleDefault
                  handler:^(UIAlertAction *action) {
                    if (token != svcToken || !nclr_voice_live(token))
                      return;
                    NSString *title = uuid ? @"" : fields.firstObject.text;
                    NSString *password = fields.lastObject.text ?: @"";
                    svc_group_result(token, uuid.bytes, title.UTF8String,
                                     password.UTF8String, (uint8_t)i);
                  }];
      [a addAction:go];
    }
    [svcPresenter() presentViewController:a animated:YES completion:nil];
  });
}
