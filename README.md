# S3 Downloader

A lightweight desktop application built with Rust for downloading and synchronizing files from publicly accessible S3-compatible storage buckets.

Simply provide a bucket URL, select a local destination, configure your download preferences, and let S3 Downloader handle the rest.

## Features

- **Bucket Validation** — Verify bucket URLs and check whether object listings are publicly accessible.
- **Bulk Downloads** — Download all available objects from a bucket in a single operation.
- **File Filtering** — Download only specific file types using extension-based filters.
- **Path Exclusions** — Exclude specific directories or object prefixes from downloads.
- **Concurrent Downloads** — Configure up to 32 simultaneous downloads to optimize transfer performance.
- **Real-Time Monitoring** — Track download progress and view a color-coded activity log.
- **Download Cancellation** — Stop an ongoing download operation at any time.
- **Incremental Synchronization** — Automatically skip unchanged files using ETag, file size, and modification timestamps.
- **Automatic Retries** — Retry temporary network and server errors up to four times.
- **Local Indexing** — Maintain a local metadata index to avoid unnecessary downloads between sessions.

## Requirements

- Rust and Cargo (stable toolchain).
- Access to a publicly readable S3-compatible bucket.
- Object listing and read permissions enabled on the target bucket.

No AWS credentials or account configuration are required for publicly accessible buckets.

## Getting Started

### Run from source

Clone the repository:

```powershell
git clone https://github.com/laxe4k/s3-downloader.git
cd s3-downloader
```

Run the application:

```powershell
cargo run
```

### Build a release executable

```powershell
cargo build --release
```

The optimized executable will be generated in:

```text
target/release/
```

For development builds, the executable is located in:

```text
target/debug/
```

## Usage

1. **Enter a Bucket URL** — Provide the base URL of the public S3-compatible bucket.
2. **Verify Access** — Click `Verify` to check whether the bucket exposes a valid object listing.
3. **Select Destination** — Choose the local directory where downloaded files will be stored.
4. **Configure Exclusions** — Optionally specify bucket paths to exclude, one per line.
5. **Filter File Types** — Optionally enter file extensions separated by commas.
6. **Set Download Concurrency** — Choose the number of simultaneous downloads (1–32).
7. **Start Downloading** — Launch the operation and monitor its progress in real time.

### File Filtering

Specify the extensions you want to download:

```text
.png, .jpg, .jpeg, .pdf
```

Leave the field empty to download all available files.

### Path Exclusions

Excluded paths are interpreted as prefixes relative to the bucket.

For example:

```text
private/
temporary/
internal/backups/
```

Objects whose keys start with one of these prefixes will be excluded from the download.

## Incremental Synchronization

S3 Downloader maintains a local metadata index in the destination directory:

```text
.s3-image-downloader-index.tsv
```

This index stores information about previously downloaded objects and allows the application to identify files that have not changed.

Before downloading an object again, the application compares available metadata:

- **ETag** — Object identifier provided by the storage service.
- **File Size** — Object size in bytes.
- **Last Modified** — Object modification timestamp.

If no matching index entry exists, the application can compare the local file's MD5 checksum with the bucket ETag before deciding whether another download is necessary.

This reduces unnecessary transfers and makes repeated synchronization more efficient.

## Error Handling

Temporary network and server errors are automatically retried up to four times.

Folder marker objects ending in `/` are ignored, and local directories are created automatically when needed.

Files are downloaded only when the bucket allows the application to list and read them.

## Technical Details

- **Language:** Rust
- **Build System:** Cargo
- **Storage Protocol:** S3-compatible object storage
- **Metadata:** ETag, file size and modification timestamps
- **Local Index:** TSV

## Legal Notice

S3 Downloader is intended for retrieving files from publicly accessible S3-compatible storage buckets.

Users are responsible for ensuring that they have the necessary rights and permissions to access, download, reproduce and use the files they retrieve.

Public accessibility does not necessarily mean that files are free of copyright, licensing or other intellectual property restrictions.

S3 Downloader does not bypass authentication, access controls or security restrictions. It only retrieves objects that the target storage service explicitly permits the application to list and read.

The developer is not responsible for unauthorized use of the application or for files downloaded by its users.

## License

See [LICENSE](LICENSE) for licensing information.
