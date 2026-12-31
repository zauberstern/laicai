#!/usr/bin/env python3
"""Does a small language model learn on the books? The rules are in PROTOCOL.md, way 2.

    desk.py score MODEL OUT [ADAPTER]    the fixed questions, answered by the likeliest words
    desk.py train MODEL ADAPTER          GRPO with TRL, the desk as its environment
    desk.py table BEFORE AFTER           the comparison

Needs torch, trl, peft and transformers. No question that is scored is trained on.
"""

import json
import os
import re
import sys

import numpy as np

from laicai_gym.books import TOOLS, Desk, heard

# Seeds of questions: those scored, and where those trained on begin.
SCORED = range(900_000, 900_060)
FIRST = 1_000
WAYS = ("wealth", "cash", "largest", "sector", "trade")
SYSTEM = "You are the assistant of a wealth manager. Use the tools to look things up. Then answer in as few words as the question allows."
TURNS = 4
STEPS = 60
DRAWS = 10_000


def tools(desk):
    return [getattr(desk, name) for name in TOOLS]


def score(model, out, adapter=None, seeds=SCORED, heat=0.0):
    """Asks the model a question for each seed; with `heat`, its words are drawn as in training. Goes on where OUT ends."""
    import torch
    from transformers import AutoModelForCausalLM, AutoTokenizer

    torch.manual_seed(0)
    drawn = {"do_sample": True, "temperature": heat} if heat else {"do_sample": False, "temperature": None, "top_p": None, "top_k": None}
    words = AutoTokenizer.from_pretrained(model, padding_side="left")
    net = AutoModelForCausalLM.from_pretrained(model, dtype=torch.bfloat16)
    if adapter:
        from peft import PeftModel

        net = PeftModel.from_pretrained(net, adapter)
    net.eval()
    done = {json.loads(line)["seed"] for line in open(out)} if os.path.exists(out) else set()
    seeds = [seed for seed in seeds if seed not in done]
    with open(out, "a") as file:
        for first in range(0, len(seeds), 12):
            now = seeds[first : first + 12]
            desks = [Desk() for _ in now]
            talks = [[{"role": "system", "content": SYSTEM}, {"role": "user", "content": desk.reset(seed=seed, way=WAYS[seed % len(WAYS)])}] for desk, seed in zip(desks, now)]
            open_ = list(range(len(now)))
            for _ in range(TURNS):
                if not open_:
                    break
                texts = [words.apply_chat_template(talks[i], tools=tools(desks[i]), add_generation_prompt=True, tokenize=False, enable_thinking=False) for i in open_]
                given = words(texts, return_tensors="pt", padding=True)
                with torch.inference_mode():
                    said = net.generate(**given, max_new_tokens=160, **drawn)[:, given["input_ids"].shape[1] :]
                still = []
                for i, text in zip(open_, words.batch_decode(said, skip_special_tokens=True)):
                    calls = []
                    for call in re.findall(r"<tool_call>\s*(.*?)\s*</tool_call>", text, re.S):
                        try:
                            call = json.loads(call)
                            calls.append((call["name"], dict(call["arguments"])))
                        except (ValueError, KeyError, TypeError):
                            pass
                    if not calls:
                        talks[i].append({"role": "assistant", "content": text})
                        continue
                    talks[i].append({"role": "assistant", "content": "", "tool_calls": [{"type": "function", "function": {"name": name, "arguments": arguments}} for name, arguments in calls]})
                    for name, arguments in calls:
                        try:
                            told = {tool.__name__: tool for tool in tools(desks[i])}[name](**arguments)
                        except (KeyError, TypeError) as wrong:
                            told = f"error: {wrong}"
                        talks[i].append({"role": "tool", "name": name, "content": told})
                    if desks[i]._said is None:
                        still.append(i)
                open_ = still
            heard(talks, desks)
            for desk, seed, talk in zip(desks, now, talks):
                print(json.dumps({"seed": seed, "way": desk._way, "reward": desk.get_reward(), "talk": talk[2:]}), file=file, flush=True)


def train(model, adapter):
    """Goes on from the last fifth step where it was stopped."""
    import torch
    from datasets import Dataset
    from peft import LoraConfig
    from transformers.trainer_utils import get_last_checkpoint
    from trl import GRPOConfig, GRPOTrainer

    class Asked(Desk):
        """The kinds of question that are scored, each as often as the others."""

        def __init__(self):
            super().__init__(WAYS)

    rows = [{"prompt": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": ""}], "seed": FIRST + n, "way": WAYS[n % len(WAYS)]} for n in range(2 * STEPS)]
    settings = GRPOConfig(
        output_dir=adapter, use_cpu=True, bf16=False, fp16=False, max_steps=STEPS, seed=0, shuffle_dataset=False,
        per_device_train_batch_size=1, gradient_accumulation_steps=8, num_generations=4, learning_rate=2e-4, max_completion_length=360,
        max_tool_calling_iterations=TURNS, logging_steps=1, save_strategy="steps", save_steps=5, save_total_limit=1, report_to="none", temperature=1.0,
        chat_template_kwargs={"enable_thinking": False}, gradient_checkpointing=False, model_init_kwargs={"dtype": torch.bfloat16},
    )
    trainer = GRPOTrainer(
        model=model, args=settings, train_dataset=Dataset.from_list(rows), environment_factory=Asked, reward_funcs=[heard],
        peft_config=LoraConfig(r=16, lora_alpha=32, target_modules=["q_proj", "v_proj", "k_proj", "o_proj"], task_type="CAUSAL_LM"),
    )
    trainer.train(resume_from_checkpoint=get_last_checkpoint(adapter) if os.path.isdir(adapter) else None)
    trainer.save_model(adapter)
    with open(os.path.join(adapter, "training.jsonl"), "w") as file:
        for line in trainer.state.log_history:
            print(json.dumps(line), file=file)


def table(before, after):
    rows = [{(row := json.loads(line))["seed"]: row for line in open(name)} for name in (before, after)]
    seeds = sorted(rows[0].keys() & rows[1].keys())
    paid = np.array([[each[seed]["reward"] for seed in seeds] for each in rows])
    dice = np.random.default_rng(0)
    draws = (paid[1] - paid[0])[dice.integers(len(seeds), size=(DRAWS, len(seeds)))].mean(1)
    print(f"{len(seeds)} questions never trained on: before {paid[0].mean():.3f}, after {paid[1].mean():.3f}")
    print(f"  difference {paid[1].mean() - paid[0].mean():+.3f}, 95% {np.quantile(draws, 0.025):+.3f} to {np.quantile(draws, 0.975):+.3f}")
    for way in WAYS:
        own = [i for i, seed in enumerate(seeds) if rows[0][seed]["way"] == way]
        print(f"  {way:8} {paid[0][own].mean():.2f} to {paid[1][own].mean():.2f} of {len(own)}")


if __name__ == "__main__":
    {"score": score, "train": train, "table": table}[sys.argv[1]](*sys.argv[2:])
