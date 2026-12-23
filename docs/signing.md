# Code signing

Windows releases are signed through [SignPath](https://signpath.io), which signs open-source projects
for free with a certificate issued to SignPath Foundation. A signed `margin.exe` builds download
reputation with Microsoft SmartScreen, Edge and Chrome under one certificate instead of starting from
zero with every release, so the "not commonly downloaded" warnings fade over time.

The release workflow ([build.yml](../.github/workflows/build.yml)) signs automatically once SignPath
is set up. Until then it builds unsigned releases exactly as before.

## One-time setup

1. **Apply** for the SignPath Foundation open-source program at <https://signpath.org> with this
   repository. The README's [Code signing policy](../README.md#code-signing-policy) section is the
   policy page they ask for.
2. **After approval**, in the SignPath web app:
   - Create (or use the provided) project with the slug `margin`. If you pick another slug, set the
     repository variable `SIGNPATH_PROJECT_SLUG` to it.
   - Link the project to this GitHub repository as a trusted build system, as SignPath's GitHub
     guide describes.
   - Set the project's artifact configuration to the contents of
     [.signpath/artifact-configuration.xml](../.signpath/artifact-configuration.xml).
   - Check that the signing policies are named `release-signing` and `test-signing`.
   - Create an API token for a CI user that may submit signing requests.
3. **In this repository** (Settings → Secrets and variables → Actions):
   - Secret `SIGNPATH_API_TOKEN`: the API token.
   - Variable `SIGNPATH_ORGANIZATION_ID`: your SignPath organization ID.
4. **Test it**: run the workflow by hand from the Actions tab (it uses `test-signing`), then bump
   `version` in `Cargo.toml` on `main` for a real release. Release signing waits up to an hour for
   an approver to confirm the request in SignPath.

## Checking a release

```powershell
Get-AuthenticodeSignature .\margin.exe | Format-List Status, SignerCertificate
```

`Status` should be `Valid`, with SignPath Foundation as the signer.

# Signing the Mac app

Apple's own certificates cost about $99 a year, so Margin.app is signed with a free self-signed one.
macOS doesn't trust it any more than an unsigned app, but it gives every release the same identity:
the Accessibility permission a user gave to one version then also counts for the next. Without it the
build still works, signed "ad hoc", and users have to allow Margin again after every update.

## One-time setup

In Git Bash, Linux or a Mac with OpenSSL 3, in a folder outside this repository:

```sh
export MSYS_NO_PATHCONV=1
openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -keyout margin.key -out margin.crt \
  -subj "/CN=Margin self-signed" -addext "basicConstraints=critical,CA:false" \
  -addext "keyUsage=critical,digitalSignature" -addext "extendedKeyUsage=critical,codeSigning"
openssl pkcs12 -export -legacy -inkey margin.key -in margin.crt -out margin.p12   # asks for a password
base64 -w0 margin.p12 > margin.txt      # on a Mac: base64 -i margin.p12 -o margin.txt
```

In this repository (Settings → Secrets and variables → Actions) add two secrets:

- `MACOS_CERT_P12`: the contents of `margin.txt`
- `MACOS_CERT_PASSWORD`: the password you chose

Keep `margin.p12` and its password somewhere safe, then delete the other files. With a new certificate
every user has to allow Margin once more. Never commit any of these files.

## Checking a build

```sh
codesign -d -r- Margin.app
```

It should print `identifier "io.github.arxhr007.margin" and certificate leaf = H"..."`, with the same
value for every release. `cdhash` instead means the build was signed ad hoc.
