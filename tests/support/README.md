# Account test service

A temporary loopback HTTP listener supplies a synthetic active account, failed sign-ins, and inactive profiles for CLI subprocess tests. It accepts only the fixture credentials and runs only in the test process. Enable the `development-api` Cargo feature to connect a local client to it.
