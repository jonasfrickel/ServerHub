#import <AppKit/AppKit.h>

typedef void (*PromiseWrite)(void *, const char *, void *);
typedef void (*PromiseRelease)(void *);
typedef void (*PromiseCancel)(void *);

@interface ServerHubFilePromise : NSObject <NSFilePromiseProviderDelegate, NSDraggingSource>
@property(copy) NSString *fileName;
@property(assign) void *rustContext;
@property(assign) PromiseWrite writeCallback;
@property(assign) PromiseRelease releaseCallback;
@property(assign) PromiseCancel cancelCallback;
@property BOOL dragEnded;
@property BOOL writeRequested;
@property BOOL writeFinished;
- (void)finishDrag:(NSDragOperation)operation;
@end

static NSMutableSet<ServerHubFilePromise *> *activePromises;

@implementation ServerHubFilePromise
- (NSString *)filePromiseProvider:(NSFilePromiseProvider *)provider
                 fileNameForType:(NSString *)fileType {
    return self.fileName;
}

- (void)filePromiseProvider:(NSFilePromiseProvider *)provider
         writePromiseToURL:(NSURL *)url
         completionHandler:(void (^)(NSError *))completionHandler {
    self.writeRequested = YES;
    void (^finished)(NSError *) = ^(NSError *error) {
        completionHandler(error);
        dispatch_async(dispatch_get_main_queue(), ^{
            self.writeFinished = YES;
            if (self.dragEnded) [activePromises removeObject:self];
        });
    };
    void *completion = (__bridge_retained void *)[finished copy];
    self.writeCallback(self.rustContext, url.fileSystemRepresentation, completion);
}

- (NSDragOperation)draggingSession:(NSDraggingSession *)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return context == NSDraggingContextOutsideApplication ? NSDragOperationCopy : NSDragOperationNone;
}

- (BOOL)ignoreModifierKeysForDraggingSession:(NSDraggingSession *)session {
    return YES;
}

- (void)draggingSession:(NSDraggingSession *)session
          endedAtPoint:(NSPoint)point
             operation:(NSDragOperation)operation {
    [self finishDrag:operation];
}

- (void)finishDrag:(NSDragOperation)operation {
    self.dragEnded = YES;
    if (operation == NSDragOperationNone) {
        self.cancelCallback(self.rustContext);
        [activePromises removeObject:self];
    } else if (self.writeFinished) {
        [activePromises removeObject:self];
    } else if (!self.writeRequested) {
        __weak ServerHubFilePromise *pending = self;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            ServerHubFilePromise *source = pending;
            if (source && !source.writeRequested) {
                source.cancelCallback(source.rustContext);
                [activePromises removeObject:source];
            }
        });
    }
}

- (void)dealloc {
    self.releaseCallback(self.rustContext);
}
@end

int serverhub_begin_file_drag(void *nativeWindow, const char *fileName, int isDirectory,
                             void *context, PromiseWrite writeCallback,
                             PromiseRelease releaseCallback, PromiseCancel cancelCallback) {
    @autoreleasepool {
        ServerHubFilePromise *source = [ServerHubFilePromise new];
        source.rustContext = context;
        source.writeCallback = writeCallback;
        source.releaseCallback = releaseCallback;
        source.cancelCallback = cancelCallback;
        source.fileName = [NSString stringWithUTF8String:fileName];
        NSWindow *window = (__bridge NSWindow *)nativeWindow;
        NSView *view = window.contentView;
        if (!view || !source.fileName || (NSEvent.pressedMouseButtons & 1) == 0) {
            return 0;
        }
        NSFilePromiseProvider *provider = [[NSFilePromiseProvider alloc]
            initWithFileType:isDirectory ? @"public.folder" : @"public.data" delegate:source];
        provider.userInfo = source;
        NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:provider];
        NSPoint location = [window mouseLocationOutsideOfEventStream];
        NSPoint viewLocation = [view convertPoint:location fromView:nil];
        [item setDraggingFrame:NSMakeRect(viewLocation.x - 16, viewLocation.y - 16, 32, 32)
                     contents:[NSImage imageNamed:isDirectory ? NSImageNameFolder : NSImageNameMultipleDocuments]];
        NSEvent *event = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDragged
            location:location modifierFlags:NSEvent.modifierFlags
            timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
            context:nil eventNumber:0 clickCount:1 pressure:1.0];
        if (!activePromises) activePromises = [NSMutableSet new];
        [activePromises addObject:source];
        NSDraggingSession *session = [view beginDraggingSessionWithItems:@[item]
            event:event source:source];
        if (!session) {
            [activePromises removeObject:source];
            return 0;
        }
        session.animatesToStartingPositionsOnCancelOrFail = YES;
        return 1;
    }
}

void serverhub_complete_file_promise(void *completion, const char *message) {
    void (^handler)(NSError *) = (__bridge_transfer id)completion;
    NSError *error = message ? [NSError errorWithDomain:NSCocoaErrorDomain
        code:NSFileWriteUnknownError userInfo:@{
            NSLocalizedDescriptionKey: [NSString stringWithUTF8String:message]
        }] : nil;
    handler(error);
}

int serverhub_test_accepted_drag_retains_source(int accepted, void *context, PromiseWrite writeCallback,
                                             PromiseRelease releaseCallback, PromiseCancel cancelCallback) {
    @autoreleasepool {
        __weak ServerHubFilePromise *pending;
        @autoreleasepool {
            ServerHubFilePromise *source = [ServerHubFilePromise new];
            source.rustContext = context;
            source.writeCallback = writeCallback;
            source.releaseCallback = releaseCallback;
            source.cancelCallback = cancelCallback;
            source.fileName = @"report.txt";
            if (!activePromises) activePromises = [NSMutableSet new];
            [activePromises addObject:source];
            pending = source;
            [source finishDrag:accepted ? NSDragOperationCopy : NSDragOperationNone];
        }
        int retained = pending != nil;
        if (pending) [activePromises removeObject:pending];
        return retained;
    }
}