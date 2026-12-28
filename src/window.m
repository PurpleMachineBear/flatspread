#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>

@interface PLDelegate : NSObject <NSApplicationDelegate, WKUIDelegate>
@property(strong) NSWindow *win;
@property(strong) WKWebView *web;
@property(strong) NSURL *url;
@property void (*quit)(void);
@property char *(*stake)(void);
@property(copy) NSArray<NSString *> *choice; // to go back, or to quit all the same
@end

@implementation PLDelegate
- (void)applicationDidFinishLaunching:(NSNotification *)n {
	NSRect r = NSMakeRect(0, 0, 1320, 860);
	self.win = [[NSWindow alloc] initWithContentRect:r
		styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
		backing:NSBackingStoreBuffered defer:NO];
	self.win.title = @"Flatspread";
	self.win.minSize = NSMakeSize(900, 600);
	self.win.releasedWhenClosed = NO;
	WKWebViewConfiguration *c = [WKWebViewConfiguration new];
	if ([c.preferences respondsToSelector:NSSelectorFromString(@"setElementFullscreenEnabled:")]) // since macOS 12.3
		[c.preferences setValue:@YES forKey:@"elementFullscreenEnabled"]; // for projector mode
	c.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeNone; // the sounds after a capture
	self.web = [[WKWebView alloc] initWithFrame:r configuration:c];
	self.web.UIDelegate = self;
	self.win.contentView = self.web;
	[self.win center];
	[self.win setFrameAutosaveName:@"main"];
	[self.web loadRequest:[NSURLRequest requestWithURL:self.url]];
	[self.win makeKeyAndOrderFront:nil];
	[self.win makeFirstResponder:self.web];
	[NSApp activateIgnoringOtherApps:YES];
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)a { return YES; }
- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)a {
	const char *lost = self.stake();
	if (lost) {
		[self.win makeKeyAndOrderFront:nil]; // closing it may have been the reason
		NSAlert *ask = [NSAlert new];
		ask.messageText = @(lost);
		for (NSString *t in self.choice) [ask addButtonWithTitle:t];
		if ([ask runModal] != NSAlertSecondButtonReturn) return NSTerminateCancel;
	}
	// Disconnecting the scanner and storing what it still sends may take a moment. To say so,
	// instead of refusing, lets macOS go on when it is logging out or shutting down.
	[self.win orderOut:nil];
	void (*quit)(void) = self.quit;
	dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
		quit();
		[self performSelectorOnMainThread:@selector(gone) withObject:nil waitUntilDone:NO modes:@[NSModalPanelRunLoopMode, NSDefaultRunLoopMode]];
	});
	return NSTerminateLater;
}
- (void)gone { [NSApp replyToApplicationShouldTerminate:YES]; }
// The page does what the menus say, as far as it can at the moment. Else it is done here, if anything.
- (void)page:(NSString *)what or:(void (^)(void))else1 {
	[self.web evaluateJavaScript:[NSString stringWithFormat:@"fromMenu('%@')", what] completionHandler:^(id did, NSError *e) { if (else1 && ![did isEqual:@YES]) else1(); }];
}
- (void)undone:(id)s { [self page:@"undo" or:nil]; }
- (void)redone:(id)s { [self page:@"redo" or:nil]; }
- (void)settings:(id)s { [self page:@"settings" or:nil]; }
- (void)newBook:(id)s { [self page:@"new" or:nil]; }
- (void)import:(id)s { [self page:@"import" or:nil]; }
- (void)export:(id)s { [self page:@"export" or:nil]; }
// The size of the page one looks at, or else that of everything, for tired eyes.
- (void)plain:(id)s { [self page:@"fit" or:^{ self.web.pageZoom = 1; }]; }
- (void)larger:(id)s { [self page:@"larger" or:^{ self.web.pageZoom = MIN(self.web.pageZoom * 1.1, 2.5); }]; }
- (void)smaller:(id)s { [self page:@"smaller" or:^{ self.web.pageZoom = MAX(self.web.pageZoom / 1.1, .6); }]; }
- (void)webView:(WKWebView *)w runOpenPanelWithParameters:(WKOpenPanelParameters *)p initiatedByFrame:(WKFrameInfo *)f completionHandler:(void (^)(NSArray<NSURL *> *))done {
	NSOpenPanel *o = [NSOpenPanel openPanel];
	o.allowsMultipleSelection = p.allowsMultipleSelection;
	[o beginSheetModalForWindow:self.win completionHandler:^(NSModalResponse r) { done(r == NSModalResponseOK ? o.URLs : nil); }];
}
@end

static NSMenuItem *item(NSMenu *m, NSString *t, SEL s, NSString *k) { return [m addItemWithTitle:t action:s keyEquivalent:k]; }

// Makes what macOS adds itself, such as file panels, appear in the language of the app.
void useLanguage(const char *l) {
	@autoreleasepool {
		NSUserDefaults *d = [NSUserDefaults standardUserDefaults];
		NSMutableDictionary *a = [[d volatileDomainForName:NSArgumentDomain] mutableCopy] ?: [NSMutableDictionary new];
		a[@"AppleLanguages"] = @[@(l)];
		[d setVolatileDomain:a forName:NSArgumentDomain];
	}
}

// Returns what went wrong, if anything.
const char *moveToTrash(const char *path) {
	@autoreleasepool {
		NSError *e = nil;
		BOOL ok = [[NSFileManager defaultManager] trashItemAtURL:[NSURL fileURLWithPath:@(path)] resultingItemURL:nil error:&e];
		return ok ? NULL : strdup((e.localizedDescription ?: @"The trash is not available.").UTF8String);
	}
}

// Asks for a folder, beginning at this one, and waits for the answer. Not for the main thread.
const char *chooseFolder(const char *from, const char *ok) {
	__block char *to = NULL;
	@autoreleasepool {
		NSURL *at = [NSURL fileURLWithFileSystemRepresentation:from isDirectory:YES relativeToURL:nil];
		NSString *name = @(ok);
		dispatch_semaphore_t done = dispatch_semaphore_create(0);
		dispatch_async(dispatch_get_main_queue(), ^{
			NSOpenPanel *o = [NSOpenPanel openPanel];
			o.canChooseFiles = NO;
			o.canChooseDirectories = o.canCreateDirectories = YES;
			o.directoryURL = at;
			o.prompt = name;
			[o beginSheetModalForWindow:((PLDelegate *)NSApp.delegate).win completionHandler:^(NSModalResponse r) {
				if (r == NSModalResponseOK && o.URL) to = strdup(o.URL.fileSystemRepresentation);
				dispatch_semaphore_signal(done);
			}];
		});
		dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
	}
	return to;
}

// The languages the user reads, best first, between commas.
const char *systemLanguages(void) {
	@autoreleasepool { return strdup([[NSLocale preferredLanguages] componentsJoinedByString:@","].UTF8String); }
}

// The texts are those of the menus, in the order used below.
void runWindow(const char *url, const char *const *texts, void (*quit)(void), char *(*stake)(void)) {
	@autoreleasepool {
		[NSApplication sharedApplication];
		NSApp.activationPolicy = NSApplicationActivationPolicyRegular;
		static PLDelegate *d;
		d = [PLDelegate new];
		d.url = [NSURL URLWithString:@(url)];
		d.quit = quit;
		d.stake = stake;
		d.choice = @[@(texts[16]), @(texts[17])];
		NSApp.delegate = d;
		NSMenu *bar = [NSMenu new], *app = [NSMenu new], *edit = [[NSMenu alloc] initWithTitle:@(texts[2])];
		NSMenu *file = [[NSMenu alloc] initWithTitle:@(texts[19])];
		item(file, @(texts[20]), @selector(newBook:), @"n");
		item(file, @(texts[21]), @selector(import:), @"o");
		item(file, @(texts[22]), @selector(export:), @"e");
		item(app, @(texts[18]), @selector(settings:), @",");
		item(app, @(texts[0]), @selector(hide:), @"h");
		item(app, @(texts[1]), @selector(terminate:), @"q");
		item(edit, @(texts[3]), @selector(undone:), @"z");
		item(edit, @(texts[4]), @selector(redone:), @"Z"); // with shift
		item(edit, @(texts[5]), @selector(cut:), @"x");
		item(edit, @(texts[6]), @selector(copy:), @"c");
		item(edit, @(texts[7]), @selector(paste:), @"v");
		item(edit, @(texts[8]), @selector(selectAll:), @"a");
		NSMenu *view = [[NSMenu alloc] initWithTitle:@(texts[9])], *win = [[NSMenu alloc] initWithTitle:@(texts[13])];
		item(view, @(texts[10]), @selector(plain:), @"0");
		item(view, @(texts[11]), @selector(larger:), @"+");
		NSMenuItem *bare = item(view, @(texts[11]), @selector(larger:), @"="); // the same key without shift
		bare.hidden = bare.allowsKeyEquivalentWhenHidden = YES;
		item(view, @(texts[12]), @selector(smaller:), @"-");
		item(win, @(texts[14]), @selector(performMiniaturize:), @"m");
		item(win, @(texts[15]), @selector(performClose:), @"w");
		for (NSMenu *m in @[app, file, edit, view, win]) { NSMenuItem *i = [NSMenuItem new]; i.submenu = m; [bar addItem:i]; }
		NSApp.mainMenu = bar;
		NSApp.windowsMenu = win;
		[NSApp run];
	}
}

void showAlert(const char *text) {
	@autoreleasepool {
		[NSApplication sharedApplication];
		NSApp.activationPolicy = NSApplicationActivationPolicyRegular;
		[NSApp activateIgnoringOtherApps:YES];
		NSAlert *a = [NSAlert new];
		a.messageText = @"Flatspread";
		a.informativeText = @(text);
		[a runModal];
	}
}
