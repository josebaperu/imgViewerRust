// Finder opens a document with an Apple Event, not argv. winit owns
// NSApplication's delegate and does not implement application:openURLs:, so
// AppKit falls through to NSDocumentController, which shows
// "cannot open files in the … format." The delegate class does not exist
// until winit calls setDelegate:, and the open event is delivered after
// applicationDidFinishLaunching: returns, so both of those are hooked here.
#import <AppKit/AppKit.h>
#import <CoreServices/CoreServices.h>
#import <objc/runtime.h>

static void (*imgviewer_open_callback)(const char *path) = NULL;

void imgviewer_set_open_callback(void (*callback)(const char *path)) {
    imgviewer_open_callback = callback;
}

static void emit_path(NSString *path) {
    if (path.length == 0 || imgviewer_open_callback == NULL) {
        return;
    }
    imgviewer_open_callback(path.UTF8String);
}

static void emit_url(NSURL *url) {
    if (url == nil) {
        return;
    }
    NSString *path = url.path;
    if (path.length == 0) {
        path = url.filePathURL.path;
    }
    emit_path(path);
}

static void imgviewer_open_urls(id self, SEL _cmd, id application, NSArray<NSURL *> *urls) {
    (void)self;
    (void)_cmd;
    (void)application;
    for (NSURL *url in urls) {
        emit_url(url);
    }
}

static void imgviewer_open_files(id self, SEL _cmd, id sender, NSArray<NSString *> *filenames) {
    (void)self;
    (void)_cmd;
    (void)sender;
    for (NSString *filename in filenames) {
        emit_path(filename);
    }
}

static BOOL imgviewer_open_file(id self, SEL _cmd, id sender, NSString *filename) {
    (void)self;
    (void)_cmd;
    (void)sender;
    emit_path(filename);
    return YES;
}

static void add_open_methods(Class cls) {
    if (cls == Nil) {
        return;
    }
    class_addMethod(cls, @selector(application:openURLs:), (IMP)imgviewer_open_urls, "v@:@@");
    class_addMethod(cls, @selector(application:openFiles:), (IMP)imgviewer_open_files, "v@:@@");
    class_addMethod(cls, @selector(application:openFile:), (IMP)imgviewer_open_file, "c@:@@");
}

@interface ImgViewerOpenHandler : NSObject
- (void)handleOpenEvent:(NSAppleEventDescriptor *)event
         withReplyEvent:(NSAppleEventDescriptor *)reply;
@end

@implementation ImgViewerOpenHandler

- (void)emitDescriptor:(NSAppleEventDescriptor *)descriptor {
    if (descriptor == nil) {
        return;
    }
    NSAppleEventDescriptor *asURL = [descriptor coerceToDescriptorType:typeFileURL];
    NSURL *url = asURL.fileURLValue ?: descriptor.fileURLValue;
    if (url.path.length > 0) {
        emit_url(url);
        return;
    }
    NSInteger count = descriptor.numberOfItems;
    if (count > 0) {
        for (NSInteger index = 1; index <= count; index++) {
            [self emitDescriptor:[descriptor descriptorAtIndex:index]];
        }
        return;
    }
    NSString *text = descriptor.stringValue;
    if ([text hasPrefix:@"/"]) {
        emit_path(text);
    }
}

- (void)handleOpenEvent:(NSAppleEventDescriptor *)event
         withReplyEvent:(NSAppleEventDescriptor *)reply {
    (void)reply;
    [self emitDescriptor:[event paramDescriptorForKeyword:keyDirectObject]];
}

@end

static ImgViewerOpenHandler *imgviewer_open_handler = nil;

static void install_ae_handler(void) {
    if (imgviewer_open_handler == nil) {
        imgviewer_open_handler = [ImgViewerOpenHandler new];
    }
    [[NSAppleEventManager sharedAppleEventManager]
        setEventHandler:imgviewer_open_handler
            andSelector:@selector(handleOpenEvent:withReplyEvent:)
          forEventClass:kCoreEventClass
             andEventID:kAEOpenDocuments];
}

typedef void (*DidFinishIMP)(id, SEL, id);
static DidFinishIMP imgviewer_original_did_finish = NULL;

static void imgviewer_did_finish(id self, SEL _cmd, id notification) {
    if (imgviewer_original_did_finish != NULL) {
        imgviewer_original_did_finish(self, _cmd, notification);
    }
    // winit has finished launching. Reclaim the open-document event before
    // AppKit delivers the one queued by Finder.
    add_open_methods(object_getClass(self));
    install_ae_handler();
}

static void swizzle_did_finish(Class cls) {
    if (imgviewer_original_did_finish != NULL || cls == Nil) {
        return;
    }
    Method method = class_getInstanceMethod(cls, @selector(applicationDidFinishLaunching:));
    if (method == NULL) {
        return;
    }
    imgviewer_original_did_finish =
        (DidFinishIMP)method_setImplementation(method, (IMP)imgviewer_did_finish);
}

typedef void (*SetDelegateIMP)(id, SEL, id);
static SetDelegateIMP imgviewer_original_set_delegate = NULL;

static void imgviewer_set_delegate(id self, SEL _cmd, id delegate) {
    if (delegate != nil) {
        Class cls = object_getClass(delegate);
        add_open_methods(cls);
        swizzle_did_finish(cls);
    }
    if (imgviewer_original_set_delegate != NULL) {
        imgviewer_original_set_delegate(self, _cmd, delegate);
    }
}

typedef void (^ImgViewerOpenCompletion)(id document, BOOL alreadyOpen, NSError *error);

static void imgviewer_open_document_url(id self, SEL _cmd, NSURL *url, BOOL display,
                                        ImgViewerOpenCompletion completion) {
    (void)self;
    (void)_cmd;
    (void)display;
    emit_url(url);
    if (completion != nil) {
        completion(nil, NO, nil);
    }
}

static id imgviewer_open_document_url_error(id self, SEL _cmd, NSURL *url, BOOL display,
                                            NSError **outError) {
    (void)self;
    (void)_cmd;
    (void)display;
    emit_url(url);
    if (outError != NULL) {
        *outError = nil;
    }
    return nil;
}

static IMP replace_instance_method(Class cls, SEL sel, IMP implementation) {
    Method method = class_getInstanceMethod(cls, sel);
    if (method == NULL) {
        return NULL;
    }
    return method_setImplementation(method, implementation);
}

void imgviewer_install_open_handler(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        Class appClass = [NSApplication class];
        imgviewer_original_set_delegate = (SetDelegateIMP)replace_instance_method(
            appClass, @selector(setDelegate:), (IMP)imgviewer_set_delegate);

        // Non-document apps that declare CFBundleDocumentTypes still land here.
        // Succeeding without an NSError is what suppresses the format alert.
        Class documents = NSClassFromString(@"NSDocumentController");
        replace_instance_method(documents,
                                @selector(openDocumentWithContentsOfURL:display:completionHandler:),
                                (IMP)imgviewer_open_document_url);
        replace_instance_method(documents, @selector(openDocumentWithContentsOfURL:display:error:),
                                (IMP)imgviewer_open_document_url_error);
    });
}
