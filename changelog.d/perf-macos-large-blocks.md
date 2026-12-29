section: Fixed

- On macOS a long chat history no longer makes memory climb with every save: memory freed after a save is given back to the system instead of being kept by the allocator. A 2,000-message history stays near 75 MB where it reached 176–672 MB before.
