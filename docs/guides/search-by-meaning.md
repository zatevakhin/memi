# Search by meaning

At the end, a search for "automobile" finds "The car is parked in the garage."

At first, memi finds memories by their words. To find them by meaning, it needs an embedding service: a program with a small AI model that turns text into numbers. memi does not contain one. You can run one on your own machine, so your memories stay there.

## 1. Start a service

With [llama.cpp](https://github.com/ggml-org/llama.cpp) installed, this downloads a small model the first time and then keeps running:

```sh
llama-server --embedding -hf ggml-org/embeddinggemma-2-GGUF:Q8_0 --no-mmproj \
  --alias embeddinggemma-2 --port 8091 -c 8192 -b 8192 -ub 8192
```

`--no-mmproj` leaves out a part for pictures, 554 MB that memi does not need.

[Ollama](../reference/embeddings.md#ollama) and [hosted services](../reference/embeddings.md#hosted-and-other-services) work too. A hosted service gets to read all your memories and questions.

## 2. Tell memi

In another terminal:

```sh
memi config init --preset embeddinggemma-2 --url http://localhost:8091/v1
memi server restart
memi wait --pending
```

The first command writes the settings file. If you already have one, it refuses; then add the [section `[embedding]`](../reference/embeddings.md) yourself. The last command waits until memi has gone through your old memories. Its answer should say `"failed":0`.

## 3. Try it

```sh
memi write 'The car is parked in the garage.' --wait 10s
memi recall --text 'where is my automobile'
```

The car is found, and the line `degraded: semantic: not_configured` is gone. `memi doctor` checks the connection if it is not.

In the browser there is now a **Map**. Memories that say similar things are close together:

![The Map: points for memories, with names such as payment, planning and prices on the regions](../images/map.png)

If the service stops, memi goes on by words and tells you so.
