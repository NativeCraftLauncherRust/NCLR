#import <Foundation/Foundation.h>
#import "../ios/NCLRKeyMouseSynth.h"

static NSUInteger gFailures;

#define CHECK(cond, ...) do { \
    if (!(cond)) { gFailures += 1; \
        fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); } \
} while (0)

static NSDictionary *row(NSString *identifier, CGFloat x, CGFloat y, CGFloat w, CGFloat h,
                         NSDictionary *extra) {
    NSMutableDictionary *d = [@{@"id": identifier,
                                @"frame": [NSValue valueWithRect:NSMakeRect(x, y, w, h)]} mutableCopy];
    if (extra) [d addEntriesFromDictionary:extra];
    return d;
}

static NSArray *worldControls(void) {
    return @[
        row(@"move", 40, 250, 160, 160, nil),
        row(@"sprint", 50, 170, 60, 60, nil),
        row(@"jump", 300, 300, 60, 60, nil),
        row(@"attack", 350, 200, 60, 60, nil),
        row(@"use", 350, 120, 60, 60, nil),
        row(@"keyboard", 250, 20, 60, 60, nil),
    ];
}

static NCLRKeyMouseSynth *crosshairSynth(NSArray *controls) {
    return [[NCLRKeyMouseSynth alloc] initWithControls:controls
                                              movement:@"joystick"
                                           interaction:@"crosshair"];
}

static NSArray<NCLRKeyMouseEvent *> *touch(NCLRKeyMouseSynth *s, NSUInteger identifier,
                                           NCLRKeyMouseTouchPhase phase, CGPoint point,
                                           NSTimeInterval time) {
    return [s touch:identifier phase:phase point:point time:time];
}

static NSArray<NSNumber *> *keyDeltas(NSArray<NCLRKeyMouseEvent *> *events) {
    NSMutableArray<NSNumber *> *out = [NSMutableArray array];
    for (NCLRKeyMouseEvent *e in events) {
        if (e.type == NCLRKeyMouseEventKey && !e.repeat) {
            [out addObject:@((NSInteger)e.usage * (e.isDown ? 1 : -1))];
        }
    }
    return out;
}

static NSArray<NSNumber *> *buttonDeltas(NSArray<NCLRKeyMouseEvent *> *events) {
    NSMutableArray<NSNumber *> *out = [NSMutableArray array];
    for (NCLRKeyMouseEvent *e in events) {
        if (e.type == NCLRKeyMouseEventMouseButton) {
            [out addObject:@((NSInteger)e.button * (e.isDown ? 1 : -1))];
        }
    }
    return out;
}

static void testTapAttackAndJump(void) {
    NCLRKeyMouseSynth *s = crosshairSynth(worldControls());
    NSArray<NCLRKeyMouseEvent *> *down = touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(380, 230), 0);
    CHECK([buttonDeltas(down) isEqualToArray:@[@0]], "attack down: %@", down);
    NSArray<NCLRKeyMouseEvent *> *up = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(380, 230), 0.1);
    CHECK([buttonDeltas(up) isEqualToArray:@[@0]], "attack up: %@", up);

    down = touch(s, 2, NCLRKeyMouseTouchBegan, CGPointMake(330, 330), 0.2);
    CHECK([keyDeltas(down) isEqualToArray:@[@0x2C]], "jump down: %@", down);
    up = touch(s, 2, NCLRKeyMouseTouchEnded, CGPointMake(330, 330), 0.25);
    CHECK([keyDeltas(up) isEqualToArray:@[@(-0x2C)]], "jump up: %@", up);
}

static void testJoystickTransitions(void) {
    NCLRKeyMouseSynth *s = crosshairSynth(worldControls());
    CHECK(touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(120, 330), 0).count == 0, "centre is dead");
    NSArray<NCLRKeyMouseEvent *> *e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(120, 280), 0.02);
    CHECK([keyDeltas(e) isEqualToArray:@[@0x1A]], "joystick up = W: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(180, 330), 0.04);
    CHECK(([keyDeltas(e) isEqualToArray:@[@(-0x1A), @0x07]]), "turn right = W up D down: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(180, 270), 0.06);
    CHECK([keyDeltas(e) isEqualToArray:@[@0x1A]], "diagonal adds W: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(120, 330), 0.08);
    CHECK(([keyDeltas(e) isEqualToArray:@[@(-0x1A), @(-0x07)]]),
          "return to centre releases W and D: %@", e);
    CHECK([s.pressedControlIdentifiers count] == 1, "move still pressed while finger on it");
    e = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(120, 330), 0.1);
    CHECK(e.count == 0, "nothing left at centre: %@", e);
    CHECK(s.pressedControlIdentifiers.count == 0, "controls released");
}

static void testMultiTouchOwnership(void) {
    NCLRKeyMouseSynth *s = crosshairSynth(worldControls());
    touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(120, 280), 0);
    touch(s, 2, NCLRKeyMouseTouchBegan, CGPointMake(330, 330), 0.01);
    NSArray<NCLRKeyMouseEvent *> *up = touch(s, 2, NCLRKeyMouseTouchEnded, CGPointMake(330, 330), 0.02);
    CHECK([keyDeltas(up) isEqualToArray:@[@(-0x2C)]], "jump release does not release W: %@", up);
    CHECK([s.pressedControlIdentifiers containsObject:@"move"], "joystick still held");
    up = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(120, 280), 0.03);
    CHECK([keyDeltas(up) isEqualToArray:@[@(-0x1A)]], "joystick releases W: %@", up);
    CHECK(s.pressedControlIdentifiers.count == 0, "all up");
}

static void testCombosOrder(void) {
    NSArray *controls = @[row(@"combo", 10, 10, 80, 80, @{@"keys": @[@"Ctrl", @"W"], @"trigger": @"tap"})];
    NCLRKeyMouseSynth *s = crosshairSynth(controls);
    NSArray<NCLRKeyMouseEvent *> *down = touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(30, 30), 0);
    CHECK(([keyDeltas(down) isEqualToArray:@[@0xE0, @0x1A]]), "modifier first: %@", down);
    NSArray<NCLRKeyMouseEvent *> *up = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(30, 30), 0.1);
    CHECK(([keyDeltas(up) isEqualToArray:@[@(-0x1A), @(-0xE0)]]), "modifier last on up: %@", up);
}

static void testHoldLatchAndCancel(void) {
    NCLRKeyMouseSynth *s = crosshairSynth(worldControls());
    NSArray<NCLRKeyMouseEvent *> *e = touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(80, 200), 0);
    CHECK([keyDeltas(e) isEqualToArray:@[@0xE0]], "sprint latch down: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(80, 200), 0.1);
    CHECK(e.count == 0, "lift keeps latch: %@", e);
    CHECK([s.pressedControlIdentifiers containsObject:@"sprint"], "latch highlights");
    e = touch(s, 2, NCLRKeyMouseTouchBegan, CGPointMake(80, 200), 0.2);
    CHECK([keyDeltas(e) isEqualToArray:@[@(-0xE0)]], "second tap releases the latch: %@", e);
    e = touch(s, 2, NCLRKeyMouseTouchEnded, CGPointMake(80, 200), 0.3);
    CHECK(e.count == 0, "release after toggle is quiet: %@", e);

    NCLRKeyMouseSynth *c = crosshairSynth(worldControls());
    touch(c, 1, NCLRKeyMouseTouchBegan, CGPointMake(80, 200), 0.0);
    NSArray<NCLRKeyMouseEvent *> *cancelled = touch(c, 1, NCLRKeyMouseTouchCancelled, CGPointMake(80, 200), 0.1);
    CHECK([keyDeltas(cancelled) isEqualToArray:@[@(-0xE0)]], "cancel releases a fresh latch: %@", cancelled);
    CHECK(c.pressedControlIdentifiers.count == 0, "no latch left");
}

static void testRepeat(void) {
    NSArray *controls = @[row(@"repeat", 10, 10, 80, 80,
                               @{@"key": @"Space", @"trigger": @"repeat", @"repeatRate": @10})];
    NCLRKeyMouseSynth *s = crosshairSynth(controls);
    NSArray<NCLRKeyMouseEvent *> *e = touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(30, 30), 10.0);
    CHECK([keyDeltas(e) isEqualToArray:@[@0x2C]], "initial down: %@", e);
    CHECK([s tick:10.34].count == 0, "no repeat before 350ms");
    NSArray<NCLRKeyMouseEvent *> *r = [s tick:10.36];
    CHECK(r.count == 1 && r[0].repeat && r[0].type == NCLRKeyMouseEventKey && r[0].isDown, "repeat tick: %@", r);
    r = [s tick:10.46];
    CHECK(r.count == 1 && r[0].repeat, "second repeat: %@", r);
    e = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(30, 30), 10.5);
    CHECK([keyDeltas(e) isEqualToArray:@[@(-0x2C)]], "repeat stops on lift: %@", e);
    CHECK([s tick:20].count == 0, "no repeat after lift");
}

static void testLookTapHoldAndCancel(void) {
    NCLRKeyMouseSynth *s = crosshairSynth(worldControls());
    NSArray<NCLRKeyMouseEvent *> *e = touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(500, 100), 0);
    CHECK(e.count == 0, "look begin quiet");
    e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(520, 100), 0.02);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventLook && e[0].dx == 20 && e[0].dy == 0,
          "look delta: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(520, 100), 0.05);
    CHECK(e.count == 0, "drag is not a click: %@", e);

    e = touch(s, 2, NCLRKeyMouseTouchBegan, CGPointMake(500, 100), 0.2);
    e = touch(s, 2, NCLRKeyMouseTouchEnded, CGPointMake(500, 100), 0.3);
    CHECK(([buttonDeltas(e) isEqualToArray:@[@0, @0]]), "tap clicks left: %@", e);

    touch(s, 3, NCLRKeyMouseTouchBegan, CGPointMake(500, 100), 1.0);
    e = [s tick:1.36];
    CHECK([buttonDeltas(e) isEqualToArray:@[@0]], "hold mines: %@", e);
    e = touch(s, 3, NCLRKeyMouseTouchEnded, CGPointMake(500, 100), 1.5);
    CHECK([buttonDeltas(e) isEqualToArray:@[@0]], "mine release: %@", e);

    touch(s, 4, NCLRKeyMouseTouchBegan, CGPointMake(500, 100), 2.0);
    e = touch(s, 4, NCLRKeyMouseTouchCancelled, CGPointMake(500, 100), 2.1);
    CHECK(e.count == 0, "cancel does not click: %@", e);
}

static void testDirectTouch(void) {
    NCLRKeyMouseSynth *s = [[NCLRKeyMouseSynth alloc] initWithControls:worldControls()
                                                               movement:@"joystick"
                                                            interaction:@"touch"];
    NSArray<NCLRKeyMouseEvent *> *e = touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(500, 100), 0);
    CHECK(e.count == 2 && e[0].type == NCLRKeyMouseEventMouseMove &&
          e[0].point.x == 500 && e[0].point.y == 100 &&
          e[1].type == NCLRKeyMouseEventMouseButton && e[1].isDown,
          "direct touch moves then left-down: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(510, 120), 0.02);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventMouseMove &&
          e[0].point.x == 510 && e[0].point.y == 120, "direct drag moves pointer: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(510, 120), 0.05);
    CHECK([buttonDeltas(e) isEqualToArray:@[@0]], "direct touch releases left: %@", e);
}

static void testSwipeAndKeyboardAndUnknown(void) {
    NSArray *controls = @[
        row(@"swipe", 10, 10, 80, 80, @{@"key": @"G", @"swipe": @YES}),
        row(@"keyboard", 120, 10, 80, 80, nil),
    ];
    NCLRKeyMouseSynth *s = crosshairSynth(controls);
    NSArray<NCLRKeyMouseEvent *> *e = touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(30, 30), 0);
    CHECK([keyDeltas(e) isEqualToArray:@[@0x0A]], "G down: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(35, 32), 0.02);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventLook && e[0].dx == 5 && e[0].dy == 2,
          "swipe passes through a look delta: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(35, 32), 0.03);
    CHECK([keyDeltas(e) isEqualToArray:@[@(-0x0A)]], "G up: %@", e);

    e = touch(s, 2, NCLRKeyMouseTouchBegan, CGPointMake(150, 30), 0.1);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventKeyboard, "keyboard asks the shell: %@", e);
    e = touch(s, 2, NCLRKeyMouseTouchEnded, CGPointMake(150, 30), 0.2);
    CHECK(e.count == 0, "keyboard button lifts cleanly: %@", e);

    CHECK(touch(s, 99, NCLRKeyMouseTouchMoved, CGPointMake(1, 1), 0.3).count == 0, "unknown move ignored");
    CHECK(touch(s, 99, NCLRKeyMouseTouchEnded, CGPointMake(1, 1), 0.4).count == 0, "unknown end ignored");
}

static void testDPad(void) {
    NCLRKeyMouseSynth *s = [[NCLRKeyMouseSynth alloc] initWithControls:@[row(@"move", 40, 250, 160, 160, nil)]
                                                               movement:@"dpad"
                                                            interaction:@"crosshair"];
    NSArray<NCLRKeyMouseEvent *> *e = touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(70, 330), 0);
    CHECK([keyDeltas(e) isEqualToArray:@[@0x04]], "dpad left = A: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(120, 290), 0.02);
    CHECK(([keyDeltas(e) isEqualToArray:@[@(-0x04), @0x1A]]), "dpad up = A up, W down: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(120, 290), 0.03);
    CHECK([keyDeltas(e) isEqualToArray:@[@(-0x1A)]], "dpad release: %@", e);
}

static void testResetReplaceAndDuplicateJoystick(void) {
    NCLRKeyMouseSynth *s = crosshairSynth(worldControls());
    touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(120, 280), 0);
    touch(s, 2, NCLRKeyMouseTouchBegan, CGPointMake(330, 330), 0.01);
    NSArray<NCLRKeyMouseEvent *> *e = [s reset];
    NSSet *released = [NSSet setWithArray:keyDeltas(e)];
    CHECK(([released isEqualToSet:[NSSet setWithArray:@[@(-0x1A), @(-0x2C)]]]),
          "reset releases both: %@", e);
    CHECK(s.pressedControlIdentifiers.count == 0, "reset clears pressed");
    CHECK([s reset].count == 0, "reset is idempotent");
    CHECK(![s ownsTouch:1] && ![s ownsTouch:2], "reset forgets contacts");

    touch(s, 3, NCLRKeyMouseTouchBegan, CGPointMake(120, 280), 1);
    e = [s replaceControls:@[row(@"jump", 300, 300, 60, 60, nil)]
                  movement:@"joystick"
               interaction:@"crosshair"
                  viewport:CGSizeMake(400, 400)];
    CHECK([keyDeltas(e) isEqualToArray:@[@(-0x1A)]], "replace releases old key: %@", e);

    NCLRKeyMouseSynth *d = crosshairSynth(worldControls());
    touch(d, 1, NCLRKeyMouseTouchBegan, CGPointMake(120, 280), 0);
    e = touch(d, 2, NCLRKeyMouseTouchBegan, CGPointMake(120, 280), 0.01);
    CHECK(e.count == 0, "second joystick finger is consumed: %@", e);
    e = touch(d, 2, NCLRKeyMouseTouchEnded, CGPointMake(120, 280), 0.02);
    CHECK(e.count == 0, "second joystick lift does not release: %@", e);
    e = touch(d, 1, NCLRKeyMouseTouchEnded, CGPointMake(120, 280), 0.03);
    CHECK([keyDeltas(e) isEqualToArray:@[@(-0x1A)]], "first joystick still releases: %@", e);
}

static void testKeyMapping(void) {
    CHECK([NCLRKeyMouseSynth usageForKeyName:@"W"] == 0x1A, "W");
    CHECK([NCLRKeyMouseSynth usageForKeyName:@"Esc"] == 0x29, "Esc");
    CHECK([NCLRKeyMouseSynth usageForKeyName:@"keypad.5"] == 0x5D, "keypad 5");
    CHECK([NCLRKeyMouseSynth usageForKeyName:@"left.control"] == 0xE0, "left control");
    CHECK([NCLRKeyMouseSynth usageForKeyName:@"F3"] == 0x3C, "F3");
    CHECK([NCLRKeyMouseSynth usageForKeyName:@"not a key"] == 0, "unknown");
    // Aliases used by the launcher's keycap picker and third-party layouts.
    NSDictionary<NSString *, NSNumber *> *aliases = @{
        @"up": @0x52, @"down": @0x51, @"left": @0x50, @"right": @0x4F,
        @"lshift": @0xE1, @"rshift": @0xE5, @"lctrl": @0xE0, @"rctrl": @0xE4,
        @"lalt": @0xE2, @"ralt": @0xE6, @"lwin": @0xE3, @"rwin": @0xE7,
        @"spacebar": @0x2C, @"backtick": @0x35, @"menu": @0x65,
        @"keypadcomma": @0x85, @"keypadplus": @0x57, @"keypadminus": @0x56,
        @"keypadstar": @0x55, @"f13": @0x68, @"f24": @0x73,
        @"left.bracket": @0x2F, @"right.alt": @0xE6, @"num.lock": @0x53,
    };
    for (NSString *name in aliases) {
        CHECK([NCLRKeyMouseSynth usageForKeyName:name] == aliases[name].unsignedShortValue,
              "alias %@ -> 0x%02X", name, aliases[name].unsignedShortValue);
    }
}

static void testSecondFingerRightClickAndPinch(void) {
    NCLRKeyMouseSynth *s = crosshairSynth(worldControls());
    // First finger on empty area turns the view; a tap left-clicks.
    NSArray<NCLRKeyMouseEvent *> *e = touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(200, 200), 0);
    CHECK(e.count == 0, "first look finger is silent: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(210, 200), 0.02);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventLook, "single finger looks: %@", e);
    // The second finger presses mouse-right and pinches instead of looking.
    e = touch(s, 2, NCLRKeyMouseTouchBegan, CGPointMake(260, 200), 0.05);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventMouseButton &&
          e[0].button == 1 && e[0].isDown, "second finger holds right button: %@", e);
    e = touch(s, 2, NCLRKeyMouseTouchMoved, CGPointMake(300, 200), 0.08);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventScroll && e[0].dy > 0,
          "spreading two fingers scrolls: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(190, 200), 0.09);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventScroll && e[0].dy > 0,
          "both fingers contribute to the same pinch: %@", e);
    // A third finger is swallowed.
    CHECK(touch(s, 3, NCLRKeyMouseTouchBegan, CGPointMake(220, 200), 0.10).count == 0,
          "third finger is swallowed");
    e = touch(s, 2, NCLRKeyMouseTouchEnded, CGPointMake(300, 200), 0.12);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventMouseButton &&
          e[0].button == 1 && !e[0].isDown, "lift releases right button: %@", e);
    // With one finger left, look resumes.
    e = touch(s, 1, NCLRKeyMouseTouchMoved, CGPointMake(180, 200), 0.14);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventLook, "look resumes: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(180, 200), 0.16);
    CHECK(e.count == 0, "a moved look finger does not click: %@", e);

    // A quick two-finger tap is one right click, not a camera turn.
    e = touch(s, 4, NCLRKeyMouseTouchBegan, CGPointMake(200, 200), 1.0);
    CHECK(e.count == 0, "first tap finger is silent");
    e = touch(s, 5, NCLRKeyMouseTouchBegan, CGPointMake(240, 200), 1.02);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventMouseButton && e[0].button == 1,
          "two-finger tap presses right: %@", e);
    e = touch(s, 5, NCLRKeyMouseTouchEnded, CGPointMake(240, 200), 1.05);
    CHECK(e.count == 1 && e[0].type == NCLRKeyMouseEventMouseButton &&
          e[0].button == 1 && !e[0].isDown, "two-finger tap releases right: %@", e);
    CHECK(touch(s, 4, NCLRKeyMouseTouchEnded, CGPointMake(200, 200), 1.06).count == 0,
          "owner lift adds no left click");
}

static void testDoubleTapForwardSprint(void) {
    NCLRKeyMouseSynth *s = crosshairSynth(worldControls());
    s.doubleTapSprintEnabled = YES;
    NSArray<NCLRKeyMouseEvent *> *e = touch(s, 1, NCLRKeyMouseTouchBegan, CGPointMake(120, 270), 0);
    CHECK([keyDeltas(e) isEqualToArray:@[@(0x1A)]], "forward presses W: %@", e);
    e = touch(s, 1, NCLRKeyMouseTouchEnded, CGPointMake(120, 270), 0.10);
    CHECK([keyDeltas(e) isEqualToArray:@[@(-0x1A)]], "forward release: %@", e);
    e = touch(s, 2, NCLRKeyMouseTouchBegan, CGPointMake(120, 270), 0.25);
    NSSet *down = [NSSet setWithArray:keyDeltas(e)];
    CHECK(([down isEqualToSet:[NSSet setWithArray:@[@(0x1A), @(0xE0)]]]),
          "double tap forward holds W and sprint: %@", e);
    e = touch(s, 2, NCLRKeyMouseTouchMoved, CGPointMake(120, 330), 0.30);
    CHECK(([keyDeltas(e) isEqualToArray:@[@(-0x1A), @(-0xE0)]]),
          "leaving forward releases sprint: %@", e);
    e = touch(s, 2, NCLRKeyMouseTouchEnded, CGPointMake(120, 330), 0.35);
    CHECK(e.count == 0, "the centre lift is silent: %@", e);
}

int main(void) {
    @autoreleasepool {
        testTapAttackAndJump();
        testJoystickTransitions();
        testMultiTouchOwnership();
        testCombosOrder();
        testHoldLatchAndCancel();
        testRepeat();
        testLookTapHoldAndCancel();
        testDirectTouch();
        testSwipeAndKeyboardAndUnknown();
        testDPad();
        testResetReplaceAndDuplicateJoystick();
        testKeyMapping();
        testSecondFingerRightClickAndPinch();
        testDoubleTapForwardSprint();
        fprintf(stdout, "test_keymouse_synth: %s (%lu failures)\n",
                gFailures ? "FAILED" : "PASSED", (unsigned long)gFailures);
        return gFailures ? 1 : 0;
    }
}
