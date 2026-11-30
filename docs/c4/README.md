# C4 diagrams

Brindle's architecture drawn with the [C4 model](https://c4model.com): one system, then the processes it runs as, then what is inside each process. The diagrams are Mermaid, so GitHub renders them in place.

These pages are descriptive. `docs/architecture/` holds the rules a change must keep, `docs/code-map.md` describes each area in detail, and `openspec/specs/` specifies behaviour.

| Level | Page | Shows |
| --- | --- | --- |
| 1 | [System context](1-system-context.md) | Brindle, its user, and the systems it meets |
| 2 | [Containers](2-containers.md) | The processes and files Brindle runs as, on this machine and on a remote endpoint, and which crate builds which |
| 3 | [Components: the app](3-components-app.md) | Inside `brindle`: an overview in layers, the references that break them, then the terminal pipeline, the agent zone and the server client |
| 3 | [Components: the terminal server](3-components-server.md) | Inside `brindle-remote`: its layers, then the core, its ACP client, the holder, the relay and the management commands |
| — | [Deployment](4-deployment.md) | Where each process and file sits on Linux, on Windows, on an SSH host and in a container |
| — | [Dynamic](5-dynamic.md) | Seven flows as sequences: a keystroke, a launch, a first tab, a remote tab, an agent turn, an upgrade, a core crash |

There is no level 4 (code) page. The C4 model advises against keeping one by hand, and the types are quicker to read in the source.

## Notation

Every box carries its name, its kind and technology in brackets, and one sentence on what it does. Every arrow says what passes along it, with the protocol or mechanism in brackets where there is one.

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 300}}}%%
flowchart LR
    person["`**Person**
    *[Person]*`"]:::person
    system["`**The system**
    *[Software system]*`"]:::system
    container["`**Container**
    *[Container: technology]*
    A process or a store`"]:::container
    store[("`**Store**
    *[Container: files]*`")]:::container
    component["`**Component**
    *[Component: module]*`"]:::component
    lib["`**Library crate**
    *[Component: crate]*`"]:::lib
    external["`**External**
    *[External system]*`"]:::external

    person --> system --> container --> store
    container --> component --> lib --> external

    classDef person fill:#08427b,stroke:#052e56,color:#fff
    classDef system fill:#1168bd,stroke:#0b4884,color:#fff
    classDef container fill:#438dd5,stroke:#2e6295,color:#fff
    classDef component fill:#85bbf0,stroke:#5d82a8,color:#000
    classDef lib fill:#d9d9d9,stroke:#8a8a8a,color:#000
    classDef external fill:#8a8a8a,stroke:#5f5f5f,color:#fff
```

- A solid arrow is a call or a data flow, from the side that starts it.
- A dotted arrow is one process starting another.
- A thick red line labelled ↑, on the app's level 3 page, is a reference that points up the layering: the lower component names an item the higher one owns.
- A dashed box is a boundary: the system, a container, a thread or a machine.
- "The core" always means the terminal server's `serve` process, as in `docs/architecture/README.md`.

## Sources

The pages were written from the code, not from `docs/code-map.md`: the crate manifests, the module docs at the head of each file, the protocol tables in `remote-protocol/src/{client,holder,relay}.rs`, the role dispatch in `remote-agent/src/main.rs`, and the constants named on each page. A second, adversarial pass then read each page against the source and its corrections are in (2026-11-30). A third read the level 3 pages against the references in the code, every `use` item and `crate::` path of each crate's production code: it redrew the app's overview in the order those references keep, with the nine that point up, and added the helper's layering (2026-11-30). The boxes, protocols, constants and paths are the best checked part. The order of steps in a sequence and the prose under a diagram are the least, so check those against the file named beside them before relying on one.

## Keeping them current

Update a page in the change that makes it wrong. What makes one wrong:

- a new process, role or store (levels 2 and deployment);
- a new crate, or a changed dependency rule (the build view on the containers page);
- a module that moves between the components drawn, or a new thread (level 3);
- a reference that points up the bands, added or removed (the layering tables on the level 3 pages);
- a new protocol version, or a changed exchange (dynamic).

A new message inside an existing exchange, a new field or a new pure helper changes none of them.

To check a page before pushing, render it with the Mermaid CLI, which runs locally and fails on a diagram that doesn't parse:

```sh
mkdir -p /tmp/c4
npx -y @mermaid-js/mermaid-cli -i docs/c4/2-containers.md -o /tmp/c4/containers.png -s 2
```

Where Chromium's sandbox can't start (Ubuntu 23.10 and later restrict it), add `-p FILE` naming a file that holds `{"args":["--no-sandbox"]}`.

In a sequence diagram, a `;` in a message ends the statement, so write a comma.
