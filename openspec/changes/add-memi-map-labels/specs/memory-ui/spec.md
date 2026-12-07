## ADDED Requirements

### Requirement: The map API returns label terms for each row

`POST /api/map` SHALL also return label terms: a list of readable words and, for each row, the indexes of the words found in its summary, topics and entity keys, as aligned little-endian UInt32 matrices, base64-encoded. Terms SHALL follow the server's stopword and stemming rules for each row's language, SHALL be shown unstemmed, SHALL occur in at least two returned rows, and SHALL be computed only from rows the scope policy allows.

#### Scenario: Label terms are deterministic and policy filtered
- **WHEN** a fixture has two embedded memories in an allowed scope whose summaries share the word `deployments` and that both carry topic `scheduling` and entity `host:node1`, and two embedded memories in a disallowed scope sharing the word `zeppelin`, and the map is read twice
- **THEN** both responses are identical, the word list holds `deployments` (not its stem), `scheduling` and `node1` and does not hold `zeppelin`, and each row's indexes name the words of its own summary, topics and entities

#### Scenario: Label terms follow each row's language
- **WHEN** a fixture has embedded memories with English, German and French summaries, each language with stopwords, and two rows sharing one content word per language
- **THEN** no stopword of any of the three languages is in the word list, and each shared content word is shown in a form written in a row's summary

#### Scenario: Label terms skip rare words and numbers
- **WHEN** a fixture has summaries with a word that occurs in one row only, and a bare number, a two-letter token and a token longer than 32 characters that each occur in two rows
- **THEN** none of them is in the word list and no row refers to them

#### Scenario: Empty map has no label terms
- **WHEN** there are no eligible memories, or exactly one
- **THEN** the word list is empty and the row matrices are empty or hold no indexes

### Requirement: Map clusters the visible layout in nested levels

The Map SHALL group the points of the displayed layout, PCA or UMAP, into clusters at up to three nested levels, using point positions alone and no randomness. A group below the minimum size of its level SHALL NOT be a cluster. Clusters SHALL be recomputed when the layout changes and SHALL NOT depend on row order, pan or zoom.

#### Scenario: Clusters nest by level
- **WHEN** points form two broad regions, each made of two denser sub-regions, and a few scattered points
- **THEN** there are two level-0 clusters, each with two level-1 children that hold only points of their parent, and the scattered points belong to no cluster

#### Scenario: Clustering ignores row order
- **WHEN** the same points are given in a different row order
- **THEN** the clusters hold the same rows at the same levels with the same parents

#### Scenario: Small groups are not clusters
- **WHEN** a group of points is smaller than the minimum size of its level
- **THEN** it is no cluster at that level, and a parent with only one possible child has no children

#### Scenario: Clusters follow the projection
- **WHEN** a user views a fixture with labels on in PCA, switches to UMAP and waits until UMAP is done
- **THEN** no label is drawn while UMAP runs, and after it is done the labels are those of the UMAP layout, placed over its blobs

### Requirement: Map names a cluster by its distinctive words

The Map SHALL name each cluster with one to three words, with no language model, from terms frequent in it and rare in the other clusters of its level (c-TF-IDF). A word SHALL name at most one cluster of a level, SHALL NOT repeat a word of the parent's name, and SHALL occur in at least two rows and a tenth of the cluster's rows. A cluster with no such word SHALL be named by a scope holding at least 60 % of its points, else stay unnamed.

#### Scenario: A cluster is named by its distinctive words
- **WHEN** one cluster's rows often use `scheduler` and `taint`, every cluster's rows use `guidance`, and another cluster's rows use `invoice`
- **THEN** the first cluster is named with `scheduler` and `taint`, never `guidance`, and `invoice` is not in its name

#### Scenario: A name has one to three words
- **WHEN** a cluster has five equally distinctive words, and another has one
- **THEN** the first name has three words and the second has one

#### Scenario: Sibling names share no word
- **WHEN** two clusters of one level have the same most distinctive word
- **THEN** the larger keeps it, the smaller is named with its next words, and no word appears in two names of the level

#### Scenario: Child names skip the parent's words
- **WHEN** a cluster named `kubernetes cluster` has two children whose most distinctive words include `kubernetes`
- **THEN** the children's names hold neither `kubernetes` nor `cluster`

#### Scenario: A cluster without a distinctive word is named by its scope
- **WHEN** a cluster has no word that meets the rule and 80 % of its rows are in scope `work:billing`
- **THEN** it is named `work:billing`

#### Scenario: A cluster with no word and no dominant scope is unnamed
- **WHEN** a cluster has no word that meets the rule and its rows spread over several scopes with none holding 60 %
- **THEN** it has no name and no label is drawn for it

### Requirement: Map labels depend on the zoom

With Labels on, the Map SHALL draw each shown cluster's name at the median position of its points. At the fit zoom it SHALL show only level-0 names. A level-1 or level-2 name SHALL replace its parent's name only when the view is at least 2 or 4 times the fit zoom and at least two children of that parent qualify.

#### Scenario: Zoomed out shows broad labels
- **WHEN** a user opens the Map on the labels fixture with labels on, at 1440 and at 1024 px wide
- **THEN** only level-0 labels are drawn, between 2 and 12 of them, each over its blob, and none overlap

#### Scenario: Zoomed in shows finer labels
- **WHEN** a user then zooms in on one broad region until it is at least twice the fit zoom
- **THEN** the region's label is replaced by the labels of its sub-clusters, other regions keep or lose their labels by the same rule, and zooming back out restores the broad label

### Requirement: Map labels never overlap and stay large enough

A name SHALL show only when its cluster's footprint on screen is at least 48 px wide, 24 px high and 60 % of the name's width. Names SHALL NOT overlap or leave the plot, and at most 12 SHALL show, largest clusters first.

#### Scenario: Labels never overlap and stay capped
- **WHEN** a fixture has more than 12 qualifying clusters, or clusters whose names would overlap
- **THEN** at most 12 labels are drawn, the larger cluster keeps its label where two collide, and no two label boxes intersect or leave the plot

#### Scenario: A small cluster on screen shows no label
- **WHEN** a cluster's footprint on screen is narrower than 48 px, shorter than 24 px, or narrower than 60 % of its name
- **THEN** its label is not drawn until zooming makes it large enough

### Requirement: Map labels are flat text in the theme

A Map label SHALL be plain text in `--text` with a 3 px `--surface` outline for legibility, in 14px semibold for level 0 and 12px regular below, with no box, fill, shadow, blur, icon or animation, and SHALL NOT take pointer events. Labels SHALL be real page text, drawn in both themes.

#### Scenario: Labels use the theme tokens
- **WHEN** the Map shows labels in the light and in the dark theme
- **THEN** each label's colour is the resolved `--text`, its contrast with `--surface` is at least 4.5:1, it has no background, border, box shadow or radius, and clicking a point under a label opens that memory

### Requirement: Labels can be turned off

The Map toolbar SHALL have a `Labels` checkbox after Color by, on by default. Turning it off SHALL remove every label and turning it on SHALL draw them again. With labels on and no cluster large enough, the Map SHALL say so in plain text.

#### Scenario: Labels checkbox hides and shows labels
- **WHEN** a user opens the Map for the first time, unchecks Labels, then checks it again
- **THEN** Labels is checked on first load with labels drawn, none are drawn while it is unchecked, and they are drawn again when checked

#### Scenario: Nothing to label is said
- **WHEN** labels are on and no cluster reaches its minimum size
- **THEN** the legend says in plain text that no cluster is large enough to label, and no label is drawn

### Requirement: Labelling stays within its budget

Clustering and naming SHALL take at most 240 ms for 10 000 points and 1.5 s for 50 000 points, and a map read of 10 000 memories with label terms SHALL return within 5 s, the bound of the other 10 000-memory reads.

#### Scenario: Large maps label within budget
- **WHEN** 10 000 and 50 000 synthetic points with terms are clustered and named, and 10 000 memories are read through `POST /api/map`
- **THEN** clustering and naming take at most 240 ms and 1.5 s, and the 10 000-memory read returns the terms within 5 s

## MODIFIED Requirements

### Requirement: Map remembers its settings

Map SHALL save the projection, colour grouping and labels switch in `localStorage` when changed and restore them before the first map draw after a reload or new visit. A missing, invalid or unreadable value SHALL fall back to PCA, scope group and labels on.

#### Scenario: Map settings survive reload
- **WHEN** a user selects UMAP, colour by kind and labels off, reloads, then opens the app in a new tab
- **THEN** both loads draw UMAP coloured by kind with Labels unchecked and no label, without first drawing PCA

#### Scenario: Invalid map settings fall back
- **WHEN** the saved projection, colour grouping and labels switch are unknown values
- **THEN** Map draws PCA coloured by scope group with Labels checked and keeps working
