# Third-party notices

## potion-multilingual-128M (Model2Vec)

Tucklet ships a cut-down copy of this model's word-piece vectors and vocabulary (`src-tauri/assets/embed.bin`): about 117,000 of its 500,000 pieces, reduced from 256 to 64 dimensions and stored as 8-bit integers (`tools/train/build_embed.py`).

- Source: https://huggingface.co/minishlab/potion-multilingual-128M
- Authors: Minish Lab (Stephan Tulkens, Thomas van Dongen), https://github.com/MinishLab/model2vec
- License: MIT
- It is distilled from BAAI/bge-m3 (MIT) and uses the XLM-RoBERTa Unigram vocabulary.

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## Training data

Tucklet's topic model (`src-tauri/assets/topics.bin`) was trained on the data sets below together with text written for this project. No text from them ships with Tucklet; only the trained weights do.

### prompts.chat (Awesome ChatGPT Prompts)

- Source: https://huggingface.co/datasets/fka/prompts.chat
- License: CC0 1.0 Universal (public domain dedication)

### Amazon MASSIVE (Turkish and English, scenario labels)

- Source: https://github.com/alexa/massive (used via the SetFit/amazon_massive_scenario_tr-TR and en-US copies on Hugging Face)
- Copyright Amazon.com, Inc. or its affiliates.
- License: CC BY 4.0, https://creativecommons.org/licenses/by/4.0/
- Changes: scenarios were mapped to Tucklet's topics; some scenarios were dropped.
- Paper: FitzGerald et al., "MASSIVE: A 1M-Example Multilingual Natural Language Understanding Dataset with 51 Typologically-Diverse Languages", 2022.

### BANKING77

- Source: https://huggingface.co/datasets/PolyAI/banking77
- Copyright PolyAI.
- License: CC BY 4.0, https://creativecommons.org/licenses/by/4.0/
- Changes: all questions were labelled "finance"; intent labels were not used.
- Paper: Casanueva et al., "Efficient Intent Detection with Dual Sentence Encoders", 2020.
