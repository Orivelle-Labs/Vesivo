#include <CoreFoundation/CoreFoundation.h>
#include <Security/Security.h>
#include <stdio.h>
#include <stdlib.h>

/* Only the caller-supplied synthetic public certificate is trusted. No
 * SecItem, Keychain credential, SDK, socket or external-network operation. */
static int verify(SecCertificateRef certificate, CFStringRef hostname, long *code) {
    SecPolicyRef policy = SecPolicyCreateSSL(true, hostname);
    SecTrustRef trust = NULL;
    OSStatus status = SecTrustCreateWithCertificates(certificate, policy, &trust);
    CFRelease(policy);
    if (status != errSecSuccess) { *code = status; return 0; }
    const void *values[] = {certificate};
    CFArrayRef anchors = CFArrayCreate(NULL, values, 1, &kCFTypeArrayCallBacks);
    CFArrayRef empty = CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks);
    if ((status = SecTrustSetAnchorCertificates(trust, anchors)) == errSecSuccess)
        status = SecTrustSetAnchorCertificatesOnly(trust, true);
    if (status == errSecSuccess) status = SecTrustSetKeychains(trust, empty);
    if (status == errSecSuccess) status = SecTrustSetNetworkFetchAllowed(trust, false);
    CFRelease(anchors); CFRelease(empty);
    if (status != errSecSuccess) { *code = status; CFRelease(trust); return 0; }
    CFErrorRef error = NULL;
    int ok = SecTrustEvaluateWithError(trust, &error);
    *code = error ? CFErrorGetCode(error) : 0;
    if (error) CFRelease(error);
    CFRelease(trust);
    return ok;
}
int main(int argc, char **argv) {
    if (argc != 2) return 2;
    FILE *file = fopen(argv[1], "rb");
    if (!file) return 3;
    unsigned char bytes[8192];
    size_t count = fread(bytes, 1, sizeof(bytes), file);
    int too_large = !feof(file); fclose(file);
    if (!count || too_large) return 4;
    CFDataRef data = CFDataCreate(NULL, bytes, (CFIndex)count);
    SecCertificateRef certificate = SecCertificateCreateWithData(NULL, data);
    CFRelease(data);
    if (!certificate) return 5;
    long matching_code = 0, wrong_code = 0;
    int matching = verify(certificate, CFSTR("fixture.vesivo.invalid"), &matching_code);
    int wrong = verify(certificate, CFSTR("wrong.vesivo.invalid"), &wrong_code);
    CFRelease(certificate);
    printf("{\"matchingHostnameAccepted\":%s,\"matchingCode\":%ld,\"wrongHostnameRejected\":%s,\"wrongCode\":%ld,\"anchorsOnly\":true,\"keychainsEmpty\":true,\"networkFetchAllowed\":false,\"sdkCalls\":0,\"credentialCalls\":0}\n", matching ? "true" : "false", matching_code, !wrong ? "true" : "false", wrong_code);
    return 0;
}
