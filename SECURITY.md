# Security Policy

## Supported versions

Security fixes are released against the latest release of each line. Please
upgrade to the newest release of your line before reporting an issue.

| Line | Supported |
|---|---|
| Core (`jsonapi_core`, `jsonapi_core_derive`, `jsonapi_core_validation`), latest `1.x` (1.1) | yes |
| HTTP (`jsonapi_http`, `jsonapi_axum`), latest `0.x` (0.5) | yes |
| OpenAPI (`jsonapi_openapi`, `jsonapi_openapi_derive`), latest `0.x` (0.1) | yes |
| Older minors of any line, and `1.0.0-rc.*` | no |

## Reporting a vulnerability

Please **do not** report security vulnerabilities through public GitHub issues,
pull requests, or discussions.

Instead, use GitHub's private vulnerability reporting:

1. Go to the repository's **Security** tab.
2. Click **Report a vulnerability**.
3. Provide a description, affected versions, and reproduction steps.

You can also reach the maintainer directly via the contact on their GitHub
profile if the private advisory flow is unavailable.

We aim to acknowledge reports within a few days and will coordinate a fix and
disclosure timeline with you. Once a fix is released, the advisory will be
published with credit to the reporter (unless you prefer to remain anonymous).
