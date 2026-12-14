using System;
using System.Collections.Generic;
using System.Linq;
using System.Security.Cryptography;
using System.Security.Cryptography.Pkcs;
using System.Security.Cryptography.X509Certificates;
using MinPDF.Native.Models;

namespace MinPDF.Native.Services;

/// <summary>
/// Full standards-compliant PDF Digital Signature Engine:
/// - Generates RFC 5280 self-signed X.509 certificates + AES-256-SHA256 `.p12`/`.pfx` containers
/// - Signs PDFs via strict ISO 32000 **Incremental Updates** (Rust `minpdf-core` + .NET `SignedCms`),
///   preserving 100% of prior digital signatures without breaking existing ByteRanges!
/// - Cryptographically verifies every signature by matching `SignerInfo` issuer/serial (NOT `certs[0]`),
///   checking RSA/ECDSA/PSS signatures, validity dates (`NotBefore`/`NotAfter`), self-signed status, and `X509Chain`.
/// </summary>
public static class DigitalSignatureService
{
    public static byte[] GenerateSelfSignedPkcs12(
        string commonName,
        string organization,
        string email,
        string password,
        int validDays = 730)
    {
        using var rsa = RSA.Create(2048);
        var subjectBuilder = new X500DistinguishedNameBuilder();
        subjectBuilder.AddCommonName(string.IsNullOrWhiteSpace(commonName) ? "MinPDF Digital Signer" : commonName.Trim());
        if (!string.IsNullOrWhiteSpace(organization))
            subjectBuilder.AddOrganizationName(organization.Trim());
        if (!string.IsNullOrWhiteSpace(email))
            subjectBuilder.AddEmailAddress(email.Trim());

        var req = new CertificateRequest(subjectBuilder.Build(), rsa, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1);
        req.CertificateExtensions.Add(new X509BasicConstraintsExtension(false, false, 0, true));
        req.CertificateExtensions.Add(new X509KeyUsageExtension(
            X509KeyUsageFlags.DigitalSignature | X509KeyUsageFlags.NonRepudiation, true));
        req.CertificateExtensions.Add(new X509SubjectKeyIdentifierExtension(req.PublicKey, false));

        // RFC 5280 positive 16-byte serial number (MSB cleared!)
        byte[] serial = RandomNumberGenerator.GetBytes(16);
        serial[0] &= 0x7F;
        if (serial.All(b => b == 0)) serial[^1] = 1;

        var now = DateTimeOffset.UtcNow;
        using var cert = req.Create(req.SubjectName, X509SignatureGenerator.CreateForRSA(rsa, RSASignaturePadding.Pkcs1),
            now.AddMinutes(-5), now.AddDays(Math.Max(1, validDays)), serial);

        var pbe = new PbeParameters(PbeEncryptionAlgorithm.Aes256Cbc, HashAlgorithmName.SHA256, 100_000);
        var safeContents = new Pkcs12SafeContents();
        safeContents.AddCertificate(cert);
        safeContents.AddShroudedKey(rsa, password, pbe);
        var builder = new Pkcs12Builder();
        builder.AddSafeContentsUnencrypted(safeContents);
        builder.SealWithMac(password, HashAlgorithmName.SHA256, 100_000);
        return builder.Encode();
    }

    public static byte[] SignPdfIncremental(
        byte[] pdfBytes,
        byte[] pkcs12Bytes,
        string pkcs12Password,
        PdfSignatureRequestDto req)
    {
        using var cert = X509CertificateLoader.LoadPkcs12(
            pkcs12Bytes,
            pkcs12Password,
            X509KeyStorageFlags.Exportable | X509KeyStorageFlags.EphemeralKeySet);

        if (!cert.HasPrivateKey)
            throw new InvalidOperationException("Selected PKCS#12 certificate does not contain a private key.");

        if (string.IsNullOrWhiteSpace(req.SignerName))
            req.SignerName = cert.GetNameInfo(X509NameType.SimpleName, false) ?? "MinPDF Signer";
        if (string.IsNullOrWhiteSpace(req.SigningTimePdf))
            req.SigningTimePdf = $"D:{DateTime.UtcNow:yyyyMMddHHmmss}+00'00'";

        var (preparedPdf, meta) = RustPdfBridge.PrepareIncrementalSignature(pdfBytes, req);
        if (meta.ByteRange.Length != 4)
            throw new InvalidOperationException("Invalid incremental signature ByteRange.");

        byte[] signedSlice = ExtractByteRangeSlice(preparedPdf, meta.ByteRange);

        var contentInfo = new ContentInfo(signedSlice);
        var signedCms = new SignedCms(contentInfo, detached: true);
        var signer = new CmsSigner(SubjectIdentifierType.IssuerAndSerialNumber, cert)
        {
            DigestAlgorithm = new Oid("2.16.840.1.101.3.4.2.1"), // SHA-256
            IncludeOption = X509IncludeOption.WholeChain
        };
        signer.SignedAttributes.Add(new Pkcs9SigningTime(DateTime.UtcNow));

        signedCms.ComputeSignature(signer, silent: true);
        byte[] cmsDer = signedCms.Encode();

        return RustPdfBridge.FinalizeIncrementalSignature(
            preparedPdf, meta.ContentsHexOffset, meta.ContentsHexLen, cmsDer);
    }

    public static List<VerifiedPdfSignatureInfo> VerifyPdfSignatures(byte[] pdfBytes)
    {
        var inspected = RustPdfBridge.InspectSignatures(pdfBytes);
        var results = new List<VerifiedPdfSignatureInfo>(inspected.Count);

        foreach (var sig in inspected)
        {
            if (!sig.ByteRangeValid || string.IsNullOrWhiteSpace(sig.CmsDerHex))
            {
                results.Add(new VerifiedPdfSignatureInfo
                {
                    FieldName = sig.FieldName,
                    SignerName = sig.SignerName,
                    Reason = sig.Reason,
                    Location = sig.Location,
                    SigningTime = sig.SigningTime,
                    DocumentIntact = false,
                    CoversWholeDocument = sig.CoversWholeDocument,
                    SummaryBadge = "INVALID",
                    DetailNote = "Malformed ByteRange or empty PKCS#7 signature contents."
                });
                continue;
            }

            try
            {
                byte[] signedSlice = ExtractByteRangeSlice(pdfBytes, sig.ByteRange);
                byte[] cmsDer = Convert.FromHexString(sig.CmsDerHex);

                var signedCms = new SignedCms(new ContentInfo(signedSlice), detached: true);
                signedCms.Decode(cmsDer);

                if (signedCms.SignerInfos.Count == 0)
                    throw new CryptographicException("CMS signature contains no SignerInfo entries.");

                var signerInfo = signedCms.SignerInfos[0];
                // `.NET SignedCms` matches SignerInfo's exact IssuerAndSerialNumber/SKID — NEVER blindly certs[0]!
                var leafCert = signerInfo.Certificate;
                bool intact = false;
                string verifyErr = string.Empty;
                try
                {
                    signerInfo.CheckSignature(verifySignatureOnly: true);
                    intact = true;
                }
                catch (Exception ex)
                {
                    verifyErr = ex.Message;
                }

                var now = DateTime.UtcNow;
                bool dateValid = leafCert != null && now >= leafCert.NotBefore.ToUniversalTime() && now <= leafCert.NotAfter.ToUniversalTime();
                bool isSelfSigned = leafCert != null && IsCryptographicallySelfSigned(leafCert);
                bool chainTrusted = false;
                if (leafCert != null && intact)
                {
                    using var chain = new X509Chain();
                    chain.ChainPolicy.RevocationMode = X509RevocationMode.NoCheck; // 100% offline!
                    foreach (var extra in signedCms.Certificates)
                        chain.ChainPolicy.ExtraStore.Add(extra);
                    chainTrusted = chain.Build(leafCert);
                }

                string signerDisp = !string.IsNullOrWhiteSpace(sig.SignerName)
                    ? sig.SignerName
                    : (leafCert?.GetNameInfo(X509NameType.SimpleName, false) ?? "Unknown Signer");
                string issuerDisp = leafCert?.GetNameInfo(X509NameType.SimpleName, true) ?? "Unknown Issuer";
                string algo = signerInfo.DigestAlgorithm?.FriendlyName ?? signerInfo.DigestAlgorithm?.Value ?? "CMS";

                string badge;
                string note;
                if (!intact)
                {
                    badge = "TAMPERED";
                    note = string.IsNullOrEmpty(verifyErr) ? "Document modified after signing." : verifyErr;
                }
                else if (!dateValid)
                {
                    badge = "EXPIRED CERT";
                    note = $"Document intact, but signer certificate validity ({leafCert?.NotBefore:yyyy-MM-dd}..{leafCert?.NotAfter:yyyy-MM-dd}) expired/not yet valid.";
                }
                else if (chainTrusted && !isSelfSigned)
                {
                    badge = sig.CoversWholeDocument ? "TRUSTED & INTACT" : "INTACT (INCREMENTAL)";
                    note = sig.CoversWholeDocument
                        ? "Cryptographic digest & CA certificate chain verified."
                        : "Signature intact; subsequent incremental updates (e.g. counter-signature) exist.";
                }
                else
                {
                    badge = sig.CoversWholeDocument ? "INTACT (SELF-SIGNED)" : "INTACT (UNTRUSTED / INC)";
                    note = isSelfSigned
                        ? "Document bytes are 100% intact; signed with a self-signed certificate (not in OS Root CA)."
                        : "Document bytes are 100% intact; issuer chain is not trusted by local OS store.";
                }

                results.Add(new VerifiedPdfSignatureInfo
                {
                    FieldName = sig.FieldName,
                    SignerName = signerDisp,
                    IssuerName = issuerDisp,
                    Reason = sig.Reason,
                    Location = sig.Location,
                    SigningTime = sig.SigningTime,
                    Algorithm = algo,
                    DocumentIntact = intact,
                    CoversWholeDocument = sig.CoversWholeDocument,
                    CertificateDateValid = dateValid,
                    IsSelfSigned = isSelfSigned,
                    ChainTrusted = chainTrusted,
                    NotBefore = leafCert?.NotBefore,
                    NotAfter = leafCert?.NotAfter,
                    SummaryBadge = badge,
                    DetailNote = note
                });
            }
            catch (Exception ex)
            {
                results.Add(new VerifiedPdfSignatureInfo
                {
                    FieldName = sig.FieldName,
                    SignerName = sig.SignerName,
                    Reason = sig.Reason,
                    Location = sig.Location,
                    SigningTime = sig.SigningTime,
                    DocumentIntact = false,
                    CoversWholeDocument = sig.CoversWholeDocument,
                    SummaryBadge = "ERROR",
                    DetailNote = ex.Message
                });
            }
        }

        return results;
    }

    private static byte[] ExtractByteRangeSlice(byte[] pdfBytes, int[] br)
    {
        int b0 = br[0], b1 = br[1], b2 = br[2], b3 = br[3];
        byte[] slice = new byte[b1 + b3];
        Buffer.BlockCopy(pdfBytes, b0, slice, 0, b1);
        Buffer.BlockCopy(pdfBytes, b2, slice, b1, b3);
        return slice;
    }

    private static bool IsCryptographicallySelfSigned(X509Certificate2 cert)
    {
        if (!cert.SubjectName.RawData.AsSpan().SequenceEqual(cert.IssuerName.RawData))
            return false;
        using var chain = new X509Chain();
        chain.ChainPolicy.RevocationMode = X509RevocationMode.NoCheck;
        chain.ChainPolicy.VerificationFlags = X509VerificationFlags.AllowUnknownCertificateAuthority;
        return chain.Build(cert) && chain.ChainElements.Count == 1;
    }
}
