# Code of conduct

peabiru is a small project, and this is a short document. It says what we
are trying to build besides a routing engine, what we expect of each
other, and what happens when that fails.

## Where this comes from

The Peabiru was a network of trails that crossed South America from the
Atlantic to the Andes before the Europeans arrived. Nobody owned it, and
it existed because the people who walked it kept it open. The project
took the name on purpose.

peabiru stands on work that other people gave away. Conveyal wrote R5 and
published it; the r5r team at Ipea made it usable from R and showed what
an interface for accessibility analysis should look like; the volunteers
of OpenStreetMap drew the streets, and transit agencies publish the
timetables. None of them owed us any of it. What we owe in return is the
same openness: code that can be read, results that can be checked, and
credit where it is due.

For the way of working we borrow, as our sibling project
[Dune](https://github.com/milkway/dune) does, from the group that wrote
Unix at Bell Labs. Dennis Ritchie, looking back at why Unix was started,
wrote:

> What we wanted to preserve was not just a good environment in which
> to do programming, but a system around which a fellowship could form.
> We knew from experience that the essence of communal computing, as
> supplied by remote-access, time-shared machines, is not just to type
> programs into a terminal instead of a keypunch, but to encourage
> close communication.
>
> — Dennis M. Ritchie, "The Evolution of the Unix Time-sharing System"
> (1979)

Brian Kernighan's *UNIX: A History and a Memoir* (2019) is an account
of that fellowship from the inside, and it closes with those words. Its
argument is that Unix cannot be explained by its technical ideas alone:
it also took a place where people were trusted to choose their problems,
worked in the open, used each other's programs daily and said plainly
what they thought of them. We admire that, and it is the model for how
this project is run.

## How we work

The page numbers below are those of Kernighan's book.

**One thing, done well, that the next tool can use.** Doug McIlroy
summarised the style in 1978 (p. 169):

> (i) Make each program do one thing well. To do a new job, build
> afresh rather than complicate old programs by adding new "features."
>
> (ii) Expect the output of every program to become the input to another,
> as yet unknown, program. Don't clutter output with extraneous
> information. Avoid stringently columnar or binary input formats. Don't
> insist on interactive input.
>
> (iii) Design and build software, even operating systems, to be tried
> early, ideally within weeks. Don't hesitate to throw away the clumsy
> parts and rebuild them.
>
> (iv) Use tools in preference to unskilled help to lighten a programming
> task, even if you have to detour to build the tools and expect to throw
> some of them out after you've finished using them.

In peabiru: a function answers one question and returns a plain table,
with the same columns in R, Python, JavaScript and on the command line,
so that it can be joined, filtered and plotted by tools we have never
heard of. A new need gets a new function before an old one gets a
twelfth argument. And we build the tools that check our work, the
comparisons and the benchmarks, before we trust it.

**Less is progress.** "In the Unix world, productivity was often
measured by the number of special cases or lines of code that were
removed" (p. 166). There is one engine, and the packages are thin. A
change that deletes a special case is worth more than one that adds an
option.

**Write down what is wrong.** The Unix manual had a BUGS section,
"which acknowledged that programs do have bugs", "imperfections that
should at least be recorded even if not fixed right away" (pp. 49-51).
Here, what peabiru cannot do is an error that says so, never a silent
guess; every deliberate difference from the engine it was ported from
has an entry in the pages of differences; and a measurement that goes
against us is published with the others.

**Use what you build.** Kernighan describes McIlroy's way of leading as
"based on being one of the first users of whatever his colleagues
developed" (p. 178). peabiru is used by its authors in public
applications, and much of what it gained after its first release came
from what those applications had to write around it. If you use it and
something is awkward, that is a report we want.

**Work on problems that matter.** "As Dick Hamming said, if you don't
work on important problems, it's unlikely that you'll do important work"
(p. 171). Ours is who can reach a school, a clinic or a job, and at what
cost in time and money. Speed and elegance serve that.

**Ask, and stop to answer.** At Bell Labs "it was absolutely standard
procedure to walk into someone's office and ask for help; most often the
person being asked would drop everything to assist" (p. 173). An issue
is our office door. No question is too basic for it.

**Enjoy it.** "It takes effort to build and maintain an organization
whose members like and respect each other, and who enjoy each other's
company. This can't be created by management fiat, nor by external
consultants; it grows organically from the enjoyment of working
together, sometimes playing together, and appreciating what others do
well" (p. 174). A code of conduct cannot create that either. The rest
of this one only says what we will not let get in its way.

## What we expect

- **Criticise the work, never the person.** A pair of points peabiru
  routes wrongly, a measurement that contradicts a claim, a simpler way
  to do the same thing: these are the most useful things you can bring.
  Say them directly, and say them about the code.
- **Show the evidence.** The project settles disagreements by running
  the query. Bring the network, the call and the numbers; expect to be
  asked for them; do not take the question as distrust.
- **Assume good faith and competence.** The person on the other side
  may be new to transport analysis, to Rust, to R or to English. Answer
  the question that was asked. Nobody here is too junior to be right.
- **Be open.** Design is discussed in issues and pull requests, where
  the next person can read it. A behaviour that deliberately differs
  from R5 or r5r is written down with its reason.
- **Give credit.** peabiru began as a port of other people's code and
  runs on other people's data. Name the source of what you bring, and
  the people whose work you build on.
- **Keep it small.** Prefer the change that does one thing, and the
  explanation that fits in a paragraph.

## What we do not accept

- Insults, mockery or contempt, towards anyone, for any reason.
- Harassment or discrimination of any kind, including on the grounds of
  age, disability, ethnicity, gender identity or expression,
  nationality, race, religion, sexual orientation or level of
  experience.
- Sexual language or imagery, and unwelcome personal attention.
- Publishing someone's private information without their permission.
- Persisting after being asked to stop.

This applies in the repository (issues, pull requests, discussions,
commit messages, review comments) and wherever someone speaks for the
project.

## When something goes wrong

Write to the maintainer, André Leite, at <leite@castlab.org>. Your
report is confidential: it is not shared, and you are not named,
without your consent.

The maintainer will read it, reply to you, and act in proportion to
what happened: a private word, the removal of a comment, a temporary
block, or a permanent one. Someone who made an honest mistake and
corrects it is welcome to stay.

If your report is about the maintainer, use GitHub's own channel
instead: the "Report content" entry in the menu of any comment, issue or
pull request reaches GitHub's staff, not the project.

## References

- Brian W. Kernighan. *UNIX: A History and a Memoir*. Kindle Direct
  Publishing, 2019. ISBN 978-1695978553.
- Dennis M. Ritchie. "The Evolution of the Unix Time-sharing System".
  *Language Design and Programming Methodology*, Sydney, 1979 (Lecture
  Notes in Computer Science 79); reprinted in the *AT&T Bell
  Laboratories Technical Journal*, October 1984.
  <https://www.nokia.com/bell-labs/about/dennis-m-ritchie/hist.html>
- M. D. McIlroy, E. N. Pinson and B. A. Tague. "UNIX Time-Sharing
  System: Foreword". *The Bell System Technical Journal* 57(6),
  1899–1904, 1978. Quoted here as in Kernighan (2019), p. 169.
