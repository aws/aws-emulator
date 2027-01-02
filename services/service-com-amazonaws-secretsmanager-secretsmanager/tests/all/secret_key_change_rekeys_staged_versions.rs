// SPDX-License-Identifier: CC0-1.0

//! The rule this suite's name states — pointing a secret at another KMS key re-encrypts the
//! versions the service's own staging labels reach, which is what
//! `UpdateSecretRequest$KmsKeyId` documents — is asserted over its whole table in
//! [`crate::secret_key_change_keeps_each_versions_key`], beside the authority half of the
//! same rule in [`crate::secret_customer_key_caller_authority`].
