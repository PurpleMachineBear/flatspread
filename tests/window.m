// The window of the Mac app, tried from inside: menus, keys, wheel, two fingers, the other button
// and the panels for files go the way they go for somebody at the screen. See window.mjs.
#include "../src/window.m"

static PLDelegate *d;
static int failed;

static void onMain(void (^f)(void)) { dispatch_sync(dispatch_get_main_queue(), f); }
static void rest(double s) { [NSThread sleepForTimeInterval:s]; }
static void tell(BOOL ok, NSString *what, NSString *is) {
	printf("%s %s%s\n", ok ? "ok  " : "FAIL", what.UTF8String, ok ? "" : [@": " stringByAppendingString:is ?: @"nothing"].UTF8String);
	fflush(stdout);
	failed += !ok;
}

// What a line of JavaScript says, as text
static NSString *js(NSString *s) {
	__block NSString *r = nil;
	dispatch_semaphore_t done = dispatch_semaphore_create(0);
	onMain(^{
		[d.web evaluateJavaScript:[NSString stringWithFormat:@"String(%@)", s] completionHandler:^(id v, NSError *e) {
			r = e ? [@"error: " stringByAppendingString:e.userInfo[@"WKJavaScriptExceptionMessage"] ?: e.localizedDescription] : v;
			dispatch_semaphore_signal(done);
		}];
	});
	return dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC)) ? @"no answer" : r;
}
static BOOL until(BOOL (^f)(void), double s) {
	for (NSDate *end = [NSDate dateWithTimeIntervalSinceNow:s]; [end timeIntervalSinceNow] > 0; rest(.05)) if (f()) return YES;
	return NO;
}
static void expect(NSString *what, NSString *of, NSString *want) {
	__block NSString *is = nil;
	tell(until(^{ return [is = js(of) isEqual:want]; }, 10), what, [NSString stringWithFormat:@"%@ is %@, not %@", of, is, want]);
}

static NSPoint middle(NSString *q) { // of something in the page, as the window counts
	NSArray *p = [js([NSString stringWithFormat:@"(r => [r.left + r.width / 2, r.top + r.height / 2])(document.querySelector('%@').getBoundingClientRect())", q]) componentsSeparatedByString:@","];
	__block NSPoint at = NSZeroPoint;
	if (p.count == 2) onMain(^{ at = NSMakePoint([p[0] doubleValue], d.web.frame.size.height - [p[1] doubleValue]); });
	return at;
}
static void menu(int i, int k) { onMain(^{ [d.win makeKeyWindow]; [[NSApp.mainMenu itemAtIndex:i].submenu performActionForItemAtIndex:k]; }); }
static void command(NSString *k) { // the key with ⌘, on its way through the page to the menus
	for (int up = 0; up < 2; up++) onMain(^{
		static const struct { unichar c; int code; } KEYS[] = {{'+', 24}, {'-', 27}, {'0', 29}, {'e', 14}, {'n', 45}, {'o', 31}, {',', 43}, {'z', 6}};
		int code = 0;
		for (int i = 0; i < 8; i++) if (KEYS[i].c == [k characterAtIndex:0]) code = KEYS[i].code;
		NSEvent *e = [NSEvent keyEventWithType:up ? NSEventTypeKeyUp : NSEventTypeKeyDown location:NSZeroPoint modifierFlags:NSEventModifierFlagCommand | ([k isEqual:@"+"] ? NSEventModifierFlagShift : 0)
			timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:d.win.windowNumber context:nil characters:k charactersIgnoringModifiers:k isARepeat:NO keyCode:code];
		[NSApp sendEvent:e];
	});
	rest(.3);
}
static void mouse(NSEventType t, NSPoint p) {
	// Not through the window: one that is not in front keeps the first click for itself.
	SEL to = t == NSEventTypeLeftMouseDown ? @selector(mouseDown:) : t == NSEventTypeLeftMouseUp ? @selector(mouseUp:) : t == NSEventTypeLeftMouseDragged ? @selector(mouseDragged:) : t == NSEventTypeRightMouseDown ? @selector(rightMouseDown:) : @selector(rightMouseUp:);
	onMain(^{
		NSEvent *e = [NSEvent mouseEventWithType:t location:p modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:d.win.windowNumber context:nil eventNumber:0 clickCount:1 pressure:1];
		((void (*)(id, SEL, NSEvent *))[d.web methodForSelector:to])(d.web, to, e);
	});
}
static void click(NSPoint p) { mouse(NSEventTypeLeftMouseDown, p); mouse(NSEventTypeLeftMouseUp, p); }
static void drag(NSPoint a, NSPoint b) {
	mouse(NSEventTypeLeftMouseDown, a);
	for (int i = 1; i <= 4; i++) { mouse(NSEventTypeLeftMouseDragged, NSMakePoint(a.x + (b.x - a.x) * i / 4, a.y + (b.y - a.y) * i / 4)); rest(.03); }
	mouse(NSEventTypeLeftMouseUp, b);
}
// The window lies in the corner of the screen, so that both count alike.
// `when` is the time that the fingers moved, which the event bears however late it arrives.
static void wheelAt(uint64_t when, NSPoint p, int lines, int points) {
	onMain(^{
		CGEventRef e = CGEventCreateScrollWheelEvent(NULL, points ? kCGScrollEventUnitPixel : kCGScrollEventUnitLine, 1, points ? points : lines);
		CGEventSetTimestamp(e, when);
		CGEventSetLocation(e, CGPointMake(p.x, NSScreen.screens[0].frame.size.height - p.y));
		[d.web scrollWheel:[NSEvent eventWithCGEvent:e]];
		CFRelease(e);
	});
}
static void wheel(NSPoint p, int lines, int points) { wheelAt(clock_gettime_nsec_np(CLOCK_UPTIME_RAW), p, lines, points); }

// Two fingers that open or close. There is no way to ask the system for such an event.
@interface Fingers : NSEvent
@property NSPoint at;
@property double by;
@property NSEventPhase now;
@end
@implementation Fingers
- (NSEventType)type { return NSEventTypeMagnify; }
- (NSPoint)locationInWindow { return self.at; }
- (NSWindow *)window { return d.win; }
- (NSInteger)windowNumber { return d.win.windowNumber; }
- (CGFloat)magnification { return self.by; }
- (float)rotation { return 0; }
- (NSEventPhase)phase { return self.now; }
- (NSEventModifierFlags)modifierFlags { return 0; }
- (NSTimeInterval)timestamp { return NSProcessInfo.processInfo.systemUptime; }
@end
static void spread(NSPoint p, double by) {
	for (int i = 0; i < 6; i++) {
		onMain(^{
			Fingers *f = [Fingers new];
			f.at = p, f.by = i && i < 5 ? by / 4 : 0, f.now = i ? i < 5 ? NSEventPhaseChanged : NSEventPhaseEnded : NSEventPhaseBegan;
			[d.web magnifyWithEvent:f];
		});
		rest(.03);
	}
}

// The panel over the window, answered
static BOOL answer(NSModalResponse r, void (^first)(NSOpenPanel *)) {
	__block NSOpenPanel *o = nil;
	if (!until(^{ onMain(^{ o = (NSOpenPanel *)d.win.attachedSheet; }); return (BOOL)[o isKindOfClass:NSOpenPanel.class]; }, 10)) return NO;
	rest(.5);
	onMain(^{ if (first) first(o); [d.win endSheet:o returnCode:r]; });
	return until(^{ __block BOOL gone; onMain(^{ gone = !d.win.attachedSheet; }); return gone; }, 5);
}

static void quit(void) {}
static char *stake(void) { return NULL; }

static void script(void) {
	until(^{ onMain(^{ d = (PLDelegate *)NSApp.delegate; }); return (BOOL)(d.web != nil); }, 10);
	__block int menus = 0; // of the system, which would lie over those of the page
	onMain(^{
		[d.win setFrameAutosaveName:@""];
		[d.win setFrame:NSMakeRect(0, 0, 1320, 860) display:YES];
		// Nobody may be looking, as on a machine that only tests.
		SEL s = NSSelectorFromString(@"_setWindowOcclusionDetectionEnabled:");
		if ([d.web respondsToSelector:s]) ((void (*)(id, SEL, BOOL))[d.web methodForSelector:s])(d.web, s, NO);
		[NSNotificationCenter.defaultCenter addObserverForName:NSMenuDidBeginTrackingNotification object:nil queue:nil usingBlock:^(NSNotification *n) { menus++; [(NSMenu *)n.object cancelTracking]; }];
	});
	expect(@"the page is there", @"typeof S === 'object' && !!S", @"true");
	js(@"(window.wrong = [], addEventListener('error', e => wrong.push(e.message)), addEventListener('unhandledrejection', e => wrong.push(e.reason)), 1)");
	expect(@"it knows that it is in a window of its own", @"S.exports.choose", @"false"); // the server was started without one

	// Pages, as from the scanner
	js(@"($('empty').querySelector('button').click(), 1)");
	expect(@"the scanner is connected", @"S.scanner.status", @"on");
	for (int i = 1; i <= 4; i++) {
		js(@"($('shoot').click(), 1)");
		if (!until(^{ return [js(@"S.book ? S.book.shots.length + ' ' + S.scanner.taking : ''") isEqual:([NSString stringWithFormat:@"%d false", i])]; }, 15)) tell(NO, @"a photo is taken", js(@"JSON.stringify(S.scanner)"));
	}
	expect(@"the photos are worked on", @"S.book.shots.every(s => s.status === 'done')", @"true");

	NSString *at = @"$('viewer').open && S.book.shots.findIndex(s => s.id === cur)";
	js(@"open(S.book.shots[0].id)");
	expect(@"a page is open", at, @"0");
	rest(.5);
	NSPoint mid = middle(@"#vWrap");
	wheel(mid, -1, 0);
	expect(@"a notch of the wheel turns the page", at, @"1");
	rest(.6);
	uint64_t began = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
	for (int i = 0; i < 12; i++) { wheelAt(began + i * 16000000ull, mid, 0, -(int[]){2, 9, 22, 34, 30, 24, 18, 12, 8, 5, 3, 1}[i]); rest(.016); }
	expect(@"a push on the touchpad turns one page", at, @"2");
	rest(.8);
	expect(@"and no more than one", at, @"2");
	wheel(mid, 1, 0);
	expect(@"backwards as well", at, @"1");
	spread(mid, 1);
	expect(@"two fingers enlarge the page", @"Z > 1.6 && Z < 3", @"true");
	__block double zoom = 0;
	onMain(^{ zoom = d.web.pageZoom; });
	tell(zoom == 1, @"but not the window", @(zoom).stringValue);
	command(@"0");
	expect(@"⌘0 shows all of it", @"Z", @"1");
	command(@"+");
	expect(@"⌘+ enlarges it once", @"Z", @"1.5");
	menu(3, 3);
	expect(@"and the menu makes it smaller", @"Z", @"1");
	mouse(NSEventTypeRightMouseDown, mid), mouse(NSEventTypeRightMouseUp, mid);
	expect(@"the other button shows what can be done", @"!$('menu').hidden && $('menu').textContent.includes('Retake')", @"true");
	rest(.3);
	tell(!menus, @"and nothing else", [NSString stringWithFormat:@"%d menus of the system", menus]);
	click(NSMakePoint(20, mid.y));
	expect(@"a click beside it closes that", @"$('menu').hidden", @"true");
	rest(.5);
	expect(@"and not the viewer", @"$('viewer').open", @"true");
	click(NSMakePoint(20, mid.y));
	expect(@"and one beside the page closes the viewer", @"$('viewer').open", @"false");
	command(@"+");
	onMain(^{ zoom = d.web.pageZoom; });
	tell(zoom > 1.05 && zoom < 1.15, @"⌘+ enlarges the window once when no page is open", @(zoom).stringValue);
	menu(3, 0);
	tell(until(^{ onMain(^{ zoom = d.web.pageZoom; }); return (BOOL)(zoom == 1); }, 5), @"and the menu undoes that", @(zoom).stringValue);

	// The list of the pages
	js(@"(resize(300), scroller.scrollTop = 0, 1)");
	rest(.3);
	wheel(middle(@"#lastName"), 0, -60);
	expect(@"the wheel moves the pages, also from above them", @"scroller.scrollTop > 20", @"true");
	NSString *left = js(@"$('split').getBoundingClientRect().left");
	NSPoint s = middle(@"#split");
	drag(s, NSMakePoint(s.x - 200, s.y));
	expect(@"the line between the columns can be dragged", [NSString stringWithFormat:@"Math.abs(%@ - 200 - $('split').getBoundingClientRect().left) < 12", left], @"true");

	// Menus and their keys, each of which does its thing once
	js(@"(window.count = {}, ['booksBtn', 'export', 'file', 'gear'].forEach(i => $(i).addEventListener('click', () => count[i] = (count[i] || 0) + 1)), 1)");
	command(@"n");
	expect(@"⌘N asks for a new book", @"$('books').open + ' ' + count.booksBtn", @"true 1");
	js(@"($('books').close(), 1)");
	menu(1, 2);
	expect(@"File > Export asks what to export", @"$('exporter').open + ' ' + count.export", @"true 1");
	js(@"($('exporter').close(), 1)");
	command(@",");
	expect(@"⌘, shows the settings", @"!$('prefs').hidden + ' ' + count.gear", @"true 1");
	js(@"($('gear').click(), 1)");
	command(@"o");
	tell(answer(NSModalResponseCancel, nil), @"⌘O asks for photos", @"no panel");
	expect(@"once", @"count.file", @"1");
	rest(.5);
	__block BOOL sheet = NO;
	onMain(^{ sheet = d.win.attachedSheet != nil; });
	tell(!sheet, @"and not again", @"another panel");
	js(@"doing(() => askRemove([S.book.shots[0].id]))()");
	expect(@"a photo is removed", @"S.book.shots.length", @"3");
	command(@"z");
	expect(@"⌘Z brings it back", @"S.book.shots.length", @"4");
	menu(2, 1);
	expect(@"Edit > Redo removes it", @"S.book.shots.length", @"3");

	// The projector
	js(@"($('project').click(), 1)");
	expect(@"the projector is on", @"!$('stage').hidden", @"true");
	js(@"(window.z1 = V.z, 1)");
	rest(.3);
	wheel(middle(@"#stage"), 3, 0);
	expect(@"the wheel enlarges its picture", @"V.z > z1", @"true");
	js(@"(leave(), 1)");

	// The folder for exports
	for (int ok = 1; ok >= 0; ok--) {
		__block NSString *to = @"";
		dispatch_semaphore_t done = dispatch_semaphore_create(0);
		dispatch_async(dispatch_get_global_queue(0, 0), ^{ const char *p = chooseFolder("/usr/share", "Choose"); to = p ? @(p) : nil; dispatch_semaphore_signal(done); });
		__block NSString *prompt = nil;
		BOOL was = answer(ok ? NSModalResponseOK : NSModalResponseCancel, ^(NSOpenPanel *o) { prompt = o.prompt; });
		BOOL ended = !dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC));
		tell(was && ended && [prompt isEqual:@"Choose"] && (ok ? [to isEqual:@"/usr/share"] : !to), ok ? @"a folder is chosen" : @"or none", [NSString stringWithFormat:@"%@, panel %d, ended %d", to, was, ended]);
	}
	expect(@"nothing went wrong unseen", @"wrong.join()", @"");
	printf("%s\n", failed ? [NSString stringWithFormat:@"%d failed", failed].UTF8String : "all passed");
	fflush(stdout);
	_exit(failed ? 1 : 0);
}

int main(int n, char **a) {
	const char *texts[23];
	for (int i = 0; i < 23; i++) texts[i] = "x";
	dispatch_async(dispatch_get_global_queue(0, 0), ^{ script(); });
	runWindow(a[1], texts, quit, stake);
}
