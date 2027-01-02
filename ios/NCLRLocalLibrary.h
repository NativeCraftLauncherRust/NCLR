#import <Foundation/Foundation.h>

// Bounded, read-only inspection of an installed package or unpacked folder.
extern NSDictionary<NSString *, NSData *> * _Nonnull NCLRLibraryFiles(NSString * _Nonnull path, BOOL artworkOnly);
