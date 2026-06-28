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

**Symptom**: SSL certificate problem

**Solution**: Verify system time. Temporarily: `git config --global http.sslVerify false`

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

```toml
[plugin]
auto_update_marketplaces = false
```

## Related Issue

- #578: Plugin auto-update failure should show friendlier error messages
