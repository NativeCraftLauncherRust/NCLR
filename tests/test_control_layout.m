// Host (macOS) regression tests for the declarative control layout and the
// third-party layout importers. UIKit-free: uses only Foundation/CoreGraphics.
#import "NCLRControlLayout.h"
#import "NCLRCGRectShim.h"
#import "NCLRKeyMouseSynth.h"
#import <Foundation/Foundation.h>

static NSUInteger gFailures;
#define CHECK(cond, ...) do { \
    if (!(cond)) { gFailures += 1; fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); } \
} while (0)

static void testQuartzModel(void) {
    NSDictionary *json = @{
        @"id": @"quartz-test", @"name": @"Test layout", @"canvas": @[@360, @640],
        @"layers": @[@"default", @"aux"],
        @"buttons": @[
            @{@"id": @"jump", @"kind": @"key", @"x": @0.8, @"y": @0.7,
              @"width": @0.15, @"height": @0.15, @"keys": @[@"space"],
              @"actions": @{@"primary": @{@"keys": @[@"space"]}},
              @"longClickActions": @{@"keys": @[@"shift"]},
              @"doubleClickActions": @{@"keys": @[@"ctrl"]},
              @"extraActions": @{@"keys": @[@"e"]}},
            @{@"id": @"sneak", @"x": @0.5, @"y": @0.5, @"width": @0.1, @"height": @0.1,
              @"keys": @[@"left.shift"], @"toggle": @YES},
            @{@"id": @"ghost", @"x": @0.1, @"y": @0.1, @"width": @0.1, @"height": @0.1,
              @"keys": @[@"q"], @"passThrough": @YES},
            @{@"id": @"aux.key", @"x": @0.1, @"y": @0.2, @"width": @0.1, @"height": @0.1,
              @"keys": @[@"f"], @"layer": @"aux"},
            @{@"id": @"menu.only", @"x": @0.1, @"y": @0.3, @"width": @0.1, @"height": @0.1,
              @"keys": @[@"escape"], @"visibility": @"menu"},
        ],
    };
    NCLRControlLayout *layout = [NCLRControlLayout importAny:json];
    CHECK(layout != nil, "quartz layout imports");
    CHECK([layout.sourceFormat isEqualToString:@"quartz-native"], "quartz source format");
    CHECK(layout.buttons.count == 5, "five buttons");
    CHECK(layout.layers.count == 3, "layers include default and aux");
    CHECK([layout.rawPayload isEqualToDictionary:json], "raw payload is lossless");
    CHECK([layout.buttons[0].actions[@"long"].keys isEqualToArray:@[@"shift"]], "long action kept");
    CHECK([layout.buttons[0].actions[@"double"].keys isEqualToArray:@[@"ctrl"]], "double action kept");
    CHECK(layout.buttons[1].toggle, "toggle flag kept");
    CHECK(layout.buttons[2].passThrough, "passThrough flag kept");

    CGSize viewport = CGSizeMake(400, 800);
    NSArray *rows = [layout synthRowsForViewport:viewport activeLayer:@"default"];
    CHECK(rows.count == 2, "default layer: jump + sneak only (got %lu)", (unsigned long)rows.count);
    NSDictionary *jump = rows[0];
    CHECK([jump[@"id"] isEqualToString:@"jump"], "jump id");
    CHECK([jump[@"keys"] isEqualToArray:@[@"space"]], "jump keys");
    CGRect jumpFrame = [jump[@"frame"] CGRectValue];
    CHECK(fabs(jumpFrame.origin.x - 320) < 0.01 && fabs(jumpFrame.origin.y - 560) < 0.01,
          "jump projected into viewport");
    CHECK([rows[1][@"trigger"] isEqualToString:@"hold"], "toggle uses hold trigger");
    CHECK([jump[@"actions"][@"double"] isEqualToArray:@[@"ctrl"]], "double action exported");

    NSArray *aux = [layout synthRowsForViewport:viewport activeLayer:@"aux"];
    CHECK(aux.count == 3, "aux layer adds the aux button");
    NSArray *menu = [layout menuSynthRowsForViewport:viewport];
    CHECK(menu.count == 1 && [menu[0][@"id"] isEqualToString:@"menu.only"],
          "menu visibility filtered");

    // The projected rows feed the synth core directly.
    NCLRKeyMouseSynth *synth = [[NCLRKeyMouseSynth alloc] initWithControls:rows
                                                                 movement:@"dpad"
                                                              interaction:@"crosshair"];
    NSArray *events = [synth touch:1 phase:NCLRKeyMouseTouchBegan
                             point:CGPointMake(CGRectGetMidX(jumpFrame), CGRectGetMidY(jumpFrame))
                              time:0];
    CHECK((events.count == 1 && ((NCLRKeyMouseEvent *)events[0]).type == NCLRKeyMouseEventKey &&
         ((NCLRKeyMouseEvent *)events[0]).usage == 0x2C),
          "a declarative row produces the mapped HID key");
}

static void testForeignImports(void) {
    // Pojav: GLFW keycodes in `keycodes`, pixel coordinates on a 360x640 canvas.
    NSDictionary *pojav = @{
        @"version": @1,
        @"buttons": @[
            @{@"name": @"W", @"x": @0, @"y": @480, @"width": @60, @"height": @60,
              @"keycodes": @[@87]},
            @{@"name": @"ATK", @"x": @290, @"y": @480, @"width": @60, @"height": @60,
              @"keycodes": @[@(-1)]},
        ],
    };
    NCLRControlLayout *p = [NCLRControlLayout importAny:pojav];
    CHECK([p.sourceFormat isEqualToString:@"pojav"], "pojav detected");
    CHECK([p.rawPayload isEqualToDictionary:pojav], "pojav raw payload kept");
    NSArray *rows = [p synthRowsForViewport:CGSizeMake(360, 640) activeLayer:@"default"];
    CHECK(rows.count == 1, "W imports; unknown Pojav keycode is skipped");
    CHECK([rows[0][@"keys"] isEqualToArray:@[@"w"]], "GLFW 87 -> w");
    CHECK([rows[0][@"id"] isEqualToString:@"W"], "pojav name becomes id");
    CHECK([[NCLRControlLayout keyNameForKeyCode:340] isEqualToString:@"left.shift"], "GLFW left shift");
    CHECK([[NCLRControlLayout keyNameForKeyCode:290] isEqualToString:@"f1"], "GLFW F1");
    CHECK(([NCLRControlLayout keyNameForKeyCode:9999] == nil), "unknown GLFW code");

    NSDictionary *fcl = @{@"source": @"FCL", @"buttons": @[
        @{@"id": @"sprint", @"x": @0.2, @"y": @0.8, @"width": @0.1, @"height": @0.1, @"keycodes": @[@340]},
    ]};
    NCLRControlLayout *f = [NCLRControlLayout importAny:fcl];
    CHECK([f.sourceFormat isEqualToString:@"fcl"], "fcl detected");
    CHECK([[f synthRowsForViewport:CGSizeMake(360, 640) activeLayer:@"default"][0][@"keys"]
           isEqualToArray:@[@"left.shift"]], "fcl keycode mapped");

    NSDictionary *zl2 = @{@"controlList": @[
        @{@"id": @"use", @"x": @0.7, @"y": @0.7, @"width": @0.1, @"height": @0.1,
          @"mouseButton": @"right"},
    ]};
    NCLRControlLayout *z = [NCLRControlLayout importAny:zl2];
    CHECK([z.sourceFormat isEqualToString:@"zl2"], "zl2 detected");
    CHECK([[z synthRowsForViewport:CGSizeMake(360, 640) activeLayer:@"default"][0][@"keys"]
           isEqualToArray:@[@"mouseRight"]], "zl2 mouse action mapped");

    NSDictionary *prisma = @{@"sourceFormat": @"prisma", @"controls": @[
        @{@"id": @"esc", @"x": @0.9, @"y": @0.05, @"width": @0.08, @"height": @0.08,
          @"keys": @[@"escape"], @"visibility": @"menu"},
    ]};
    NCLRControlLayout *pr = [NCLRControlLayout importAny:prisma];
    CHECK([pr.sourceFormat isEqualToString:@"prisma"], "prisma detected");
    CHECK([pr menuSynthRowsForViewport:CGSizeMake(360, 640)].count == 1, "prisma menu row");

    CHECK([NCLRControlLayout importAny:@{}] == nil, "empty JSON rejected");
}

int main(void) {
    @autoreleasepool {
        testQuartzModel();
        testForeignImports();
        fprintf(stdout, "test_control_layout: %s (%lu failures)\n",
                gFailures ? "FAILED" : "PASSED", (unsigned long)gFailures);
        return gFailures ? 1 : 0;
    }
}
