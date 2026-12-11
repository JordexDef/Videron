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
        salt: Data("Videron Touch ID credential v1".utf8),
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

private func run() throws {
    let arguments = CommandLine.arguments
    guard arguments.count >= 2 else { throw Failure.invalid }
    let context = try authenticationContext()
    defer { context.invalidate() }
    let operation = arguments[1]
    if operation == "available" { return }
    guard arguments.count == 3 else { throw Failure.invalid }
    let binding = Data(arguments[2].utf8)
    guard binding.count == 64, binding.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) })
    else { throw Failure.invalid }
    var input = Data()
    // Pipe reads may return fewer bytes than requested.
    while input.count <= 16_384,
          let chunk = try FileHandle.standardInput.read(upToCount: min(4_096, 16_385 - input.count)),
          !chunk.isEmpty {
        input.append(chunk)
    }
    guard !input.isEmpty, input.count <= 16_384 else { throw Failure.invalid }
    let output: Data
    switch operation {
    case "seal":
        output = try seal(input, binding: binding, context: context)
    case "open":
        output = try open(input, binding: binding, context: context)
    default:
        throw Failure.invalid
    }
    try FileHandle.standardOutput.write(contentsOf: output)
}

do {
    try run()
} catch Failure.unavailable {
    exit(2)
} catch {
    if let authentication = error as? LAError,
       [.userCancel, .appCancel, .systemCancel, .userFallback].contains(authentication.code) {
        exit(3)
    }
    let native = error as NSError
    if native.domain == NSOSStatusErrorDomain, native.code == Int(errSecUserCanceled) {
        exit(3)
    }
    exit(4)
}
