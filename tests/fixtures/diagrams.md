# Mission notes

## Flight plan

```mermaid
flowchart LR
  accTitle: Flight plan
  accDescr: A mission from observation through launch to returning home.
  A((Observe)) --> B[Plan the mission]
  B --> C{Ready to launch?}
  C -->|Yes| D[Launch spacecraft]
  C -->|No| B
  D --> E[Enter transfer orbit]
  E --> F[Approach the planet]
  F --> G[Collect samples]
  G --> H[Transmit findings]
  H --> I[Return to Earth]
  I --> J((Home))
```

## Ground control

```mermaid
sequenceDiagram
  participant Earth as 地球 / Earth
  participant Mira as 探査機 / Mira
  Earth->>Mira: Begin observation
  activate Mira
  Note over Earth,Mira: Communication window
  Mira-->>Earth: Images received
  deactivate Mira
```

## Orbit status

```mermaid
stateDiagram-v2
  [*] --> Cruise
  Cruise --> Orbit: Arrival
  Orbit --> Observe
  Observe --> Orbit: Next pass
  Orbit --> [*]: Complete
```

## Author styling

```mermaid
flowchart LR
  A[Keep this color]:::custom --> B{Decision}
  B --> C((Complete))
  classDef custom fill:#123456,color:#ffffff,stroke:#abcdef
```
