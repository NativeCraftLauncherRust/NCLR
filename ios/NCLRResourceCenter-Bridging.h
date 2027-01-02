#import "NCLRLocalLibrary.h"
#import "NCLRModCommunity.h"
#import "NCLRAnimatedCursor.h"
#import "NCLRMultiplayerRoomsBridge.h"

extern char * _Nullable horizon_ios_fabric_semantic(const char * _Nonnull home,
                                                    const char * _Nonnull profile,
                                                    const char * _Nonnull request);
extern void horizon_ios_free_string(char * _Nonnull value);

extern char * _Nullable horizon_ios_game_menu(const char * _Nonnull operation,
                                              const char * _Nonnull source,
                                              const char * _Nonnull destination);

extern uint64_t horizon_ios_menu_surface(void);
extern bool horizon_ios_menu_covered(void);
extern uint8_t * _Nullable horizon_ios_menu_audio(const uint8_t * _Nonnull input, size_t length, size_t * _Nonnull outputLength);
extern void horizon_ios_free_menu_audio(uint8_t * _Nonnull data, size_t length);
