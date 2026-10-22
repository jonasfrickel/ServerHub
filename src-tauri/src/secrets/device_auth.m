#import <Foundation/Foundation.h>
#import <LocalAuthentication/LocalAuthentication.h>

int serverhub_biometrics_available(void) {
    @autoreleasepool {
        LAContext *context = [LAContext new];
        return [context canEvaluatePolicy:LAPolicyDeviceOwnerAuthenticationWithBiometrics error:nil] ? 1 : 0;
    }
}

int serverhub_authenticate_owner(const char *reason) {
    @autoreleasepool {
        LAContext *context = [LAContext new];
        if (![context canEvaluatePolicy:LAPolicyDeviceOwnerAuthentication error:nil]) return 0;
        dispatch_semaphore_t finished = dispatch_semaphore_create(0);
        __block BOOL authenticated = NO;
        [context evaluatePolicy:LAPolicyDeviceOwnerAuthentication
            localizedReason:[NSString stringWithUTF8String:reason]
            reply:^(BOOL success, NSError *error) {
                (void)error;
                authenticated = success;
                dispatch_semaphore_signal(finished);
            }];
        if (dispatch_semaphore_wait(finished, dispatch_time(DISPATCH_TIME_NOW, 120 * NSEC_PER_SEC)) != 0) {
            [context invalidate];
            return 0;
        }
        return authenticated ? 1 : 0;
    }
}