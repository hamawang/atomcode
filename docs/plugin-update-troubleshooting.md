# Plugin Update Troubleshooting

When AtomCode starts, it automatically updates installed plugin marketplaces via `git pull --ff-only`. If the update fails, you will see an error in the log.

## Common Error Types

### 1. Network Connection Errors

**Symptom**: Updating failed: unable to connect to repository server

**Solution**: Check your internet connection and proxy settings.

### 2. HTTP/2 Protocol Errors

**Symptom**: Error in the HTTP2 framing layer

**Solution**: `git config --global http.version HTTP/1.1`

### 3. SSL/TLS Certificate Errors

**Symptom**: SSL certificate problem or certificate verification failed

**Solution**:
1. Verify your system time is correct (incorrect time causes certificate validation failures)
2. Update your system CA certificate bundle:
   - macOS: `brew install ca-certificates && brew upgrade ca-certificates`
   - Ubuntu/Debian: `sudo apt-get install --reinstall ca-certificates && sudo update-ca-certificates`
   - CentOS/RHEL: `sudo yum reinstall ca-certificates && sudo update-ca-trust`
3. If using a self-signed certificate for an internal Git server, configure Git to trust that CA certificate for that server only (replace `your-internal-server.com` with the actual server URL, without path):
   `git config --global http.https://your-internal-server.com.sslCAInfo /path/to/your/ca-cert.pem`

> **WARNING**: Do NOT use `git config --global http.sslVerify false`. Disabling SSL/TLS verification globally exposes ALL your Git repositories to man-in-the-middle (MITM) attacks. Since AtomCode pulls plugin updates via Git, an attacker could inject malicious plugin code.

### 4. Authentication Errors

**Symptom**: Private repository requires authentication

**Solution**: Log in with /login or use SSH URL (git@...)

### 5. Disk Space Errors

**Solution**: Free up disk space and retry.

### 6. Branch Divergence

**Solution**: Remove and re-install the affected marketplace.

### 7. Repository Not Found

**Solution**: Verify the marketplace URL in your configuration.

## Disabling Auto-Update

If you prefer to update marketplaces manually, disable auto-update in your configuration:

```toml
[plugin]
auto_update_marketplaces = false
```

## Related Issue

- #578: Plugin auto-update failure should show friendlier error messages
