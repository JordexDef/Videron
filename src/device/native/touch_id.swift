// Secure Enclave protocol from Videron's Go client. The Rust client uses a
// separate credential namespace and calls this adapter directly in-process.
import CryptoKit
import Foundation
import LocalAuthentication
import Security

private enum Failure: Error {
    case unavailable
    case invalid
}

private struct Credential: Codable {
    let version: Int
    let enclaveKey: Data
    let ephemeralPublicKey: Data
    let ciphertext: Data
}

private func authenticationContext() throws -> LAContext {
    let context = LAContext()
    guard SecureEnclave.isAvailable,
          context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil),
          context.biometryType == .touchID else { throw Failure.unavailable }
    context.localizedReason = Locale.preferredLanguages.first?.hasPrefix("ru") == true
        ? "Разблокировать Videron" : "Unlock Videron"
    context.localizedFallbackTitle = ""
    context.touchIDAuthenticationAllowableReuseDuration = 0
    return context
}

private func encryptionKey(
    using key: SecureEnclave.P256.KeyAgreement.PrivateKey,
    with peer: P256.KeyAgreement.PublicKey,
    binding: Data
) throws -> SymmetricKey {
    // The Secure Enclave evaluates the access control on ECDH, including during enrollment.
    let sharedSecret = try key.sharedSecretFromKeyAgreement(with: peer)
    return sharedSecret.hkdfDerivedSymmetricKey(
        using: SHA256.self,
        salt: Data("Videron Rust Touch ID credential v1".utf8),
        sharedInfo: binding,
        outputByteCount: 32
    )
}

private func seal(_ secret: Data, binding: Data, context: LAContext) throws -> Data {
    guard !secret.isEmpty, secret.count <= 4_096,
          let access = SecAccessControlCreateWithFlags(
              nil,
              kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
              [.privateKeyUsage, .biometryCurrentSet],
              nil
          ) else { throw Failure.invalid }
    let enclaveKey = try SecureEnclave.P256.KeyAgreement.PrivateKey(
        accessControl: access, authenticationContext: context
    )
    let ephemeral = P256.KeyAgreement.PrivateKey()
    let secretKey = try encryptionKey(using: enclaveKey, with: ephemeral.publicKey, binding: binding)
    let sealed = try AES.GCM.seal(secret, using: secretKey, authenticating: binding)
    guard let ciphertext = sealed.combined else { throw Failure.invalid }
    return try JSONEncoder().encode(Credential(
        version: 1,
        enclaveKey: enclaveKey.dataRepresentation,
        ephemeralPublicKey: ephemeral.publicKey.x963Representation,
        ciphertext: ciphertext
    ))
}

private func open(_ input: Data, binding: Data, context: LAContext) throws -> Data {
    let record = try JSONDecoder().decode(Credential.self, from: input)
    guard record.version == 1 else { throw Failure.invalid }
    let peer = try P256.KeyAgreement.PublicKey(x963Representation: record.ephemeralPublicKey)
    let sealed = try AES.GCM.SealedBox(combined: record.ciphertext)
    let enclaveKey = try SecureEnclave.P256.KeyAgreement.PrivateKey(
        dataRepresentation: record.enclaveKey, authenticationContext: context
    )
    let secretKey = try encryptionKey(using: enclaveKey, with: peer, binding: binding)
    return try AES.GCM.open(sealed, using: secretKey, authenticating: binding)
}

// Do not prompt merely to render the checkbox.
@_cdecl("videron_touch_id_available")
public func touchIDAvailable() -> Int32 {
    return autoreleasepool {
        guard let context = try? authenticationContext() else { return 0 }
        context.invalidate()
        return 1
    }
}

// Synchronous, background thread only. No path, argv, helper or password.
// The account is an opaque 64-byte hex digest, bound into HKDF and GCM.
@_cdecl("videron_touch_id_transform")
public func touchIDTransform(
    _ enrolling: Int32,
    _ account: UnsafePointer<UInt8>,
    _ input: UnsafePointer<UInt8>,
    _ inputLength: Int32,
    _ destination: UnsafeMutablePointer<UInt8>,
    _ capacity: Int32
) -> Int32 {
    return autoreleasepool {
        guard inputLength > 0, inputLength <= 16_384, capacity > 0,
              let context = try? authenticationContext() else { return 0 }
        defer { context.invalidate() }
        let binding = Data(bytes: account, count: 64)
        var source = Data(bytes: input, count: Int(inputLength))
        defer { source.resetBytes(in: 0..<source.count) }
        do {
            var output: Data
            if enrolling == 1 {
                output = try seal(source, binding: binding, context: context)
            } else {
                output = try open(source, binding: binding, context: context)
            }
            defer { output.resetBytes(in: 0..<output.count) }
            guard !output.isEmpty, output.count <= Int(capacity) else { return 0 }
            output.copyBytes(to: destination, count: output.count)
            return Int32(output.count)
        } catch {
            // Cancellation, biometric lockout, invalidated fingerprints and
            // malformed records all return to manual authentication.
            return 0
        }
    }
}
