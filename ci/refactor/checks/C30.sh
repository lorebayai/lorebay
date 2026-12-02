#!/usr/bin/env bash
set -uo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../../.." || exit

crates=(
  aws-sdk-kms
  azure_security_keyvault
  azure_security_keyvault_keys
  gcloud-kms
  google-cloud-kms
  google-cloud-kms-v1
  vaultrs
)
packages=(
  @aws-sdk/client-kms
  @azure/keyvault-keys
  @google-cloud/kms
  node-vault
)

found=()
for crate in "${crates[@]}"; do
  grep -qxF "name = \"$crate\"" Cargo.lock && found+=("$crate")
done
for package in "${packages[@]}"; do
  grep -qE "^[[:space:]]+'?/?${package}@" pnpm-lock.yaml && found+=("$package")
done

if ((${#found[@]})); then
  printf 'Key-management service SDK in the dependency tree: %s\n' "${found[@]}"
  exit 1
fi
