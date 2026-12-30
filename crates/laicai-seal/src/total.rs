//! A signed total that everybody in it can check their own part of.
//!
//! A house says it holds 5,000,000 for its parties. Whoever audits it can
//! see that the money is there. Nobody but the parties can see whether the
//! house owes more than it says: if it left somebody out, only that party
//! can tell. So each of them is given a proof that what it has is counted.
//!
//! The parties are the leaves of a tree in which every node is the sum of
//! the two below it. **A node commits to each of its two sums by itself,**
//! with the hash that goes with it. In the tree as it was first proposed
//! (by Maxwell and Todd) a node committed only to the two added up, and a
//! house could then answer both of two parties truthfully and leave the
//! smaller of them out (Hu, Zhang and Guo, *Breaking the Binding: Attacks on
//! the Merkle Approach to Prove Liabilities and its Applications*, 2018).
//!
//! What a proof gives away: the sums of the other parts on the way up, the
//! first of which can be what one other party has. Not whose it is. Leaves
//! stand in an order only the notary can work out, and each is salted, so
//! no guess at a party and an amount can be tried.

use core::fmt;

use ed25519_dalek::{Signature, VerifyingKey};
use laicai_core::{Digest, Domain};

use crate::Notary;

/// What a total is of: which house, in what, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Of {
    /// The house's cell.
    pub cell: u32,
    /// What is counted, by the number of its ledger.
    pub asset: u32,
    /// When it was so, in seconds since 1970.
    pub second: u64,
    /// How much the house had done in that second. A total of the same
    /// moment, to the last of what was done, can only be the same total.
    pub count: u32,
}

/// What one party has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// Who.
    pub party: u32,
    /// How much.
    pub amount: u128,
}

/// A total a notary vouches for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignedTotal {
    /// Of what.
    pub of: Of,
    /// How many parties are in it.
    pub parties: u32,
    /// What they have, all together.
    pub sum: u128,
    /// The top of the tree.
    pub root: Digest,
    /// The notary's signature over all of that.
    pub signature: [u8; 64],
}

/// That one party is in a total with what it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    /// Who, and how much.
    pub part: Part,
    /// What keeps the leaf from being guessed.
    pub salt: [u8; 32],
    /// Which leaf it is, from nought.
    pub place: u32,
    /// The other half of every sum on the way up.
    pub beside: Vec<Node>,
}

/// A part of a total: a sum, and the hash that binds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    /// What is under it, added up.
    pub sum: u128,
    /// The hash of it.
    pub hash: Digest,
}

/// Why no total was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoTotal {
    /// There is nobody in it.
    Nobody,
    /// This party is there twice.
    Twice(u32),
    /// It is more than can be counted.
    TooMuch,
}

/// Why a proof is not believed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unproven {
    /// The total is not signed by this notary.
    Signature,
    /// The proof does not lead to the total.
    Path,
}

fn leaf(of: &Of, part: &Part, salt: &[u8; 32]) -> Node {
    let hash = Domain::TotalLeaf.hash_parts(&[
        &of.cell.to_le_bytes(),
        &of.asset.to_le_bytes(),
        &of.second.to_le_bytes(),
        &of.count.to_le_bytes(),
        &part.party.to_le_bytes(),
        &part.amount.to_le_bytes(),
        salt,
    ]);
    Node {
        sum: part.amount,
        hash,
    }
}

fn both(left: &Node, right: &Node) -> Option<Node> {
    let hash = Domain::TotalNode.hash_parts(&[
        &left.sum.to_le_bytes(),
        &left.hash.0,
        &right.sum.to_le_bytes(),
        &right.hash.0,
    ]);
    let sum = left.sum.checked_add(right.sum)?;
    Some(Node { sum, hash })
}

impl SignedTotal {
    fn message(&self) -> Digest {
        Domain::Total.hash_parts(&[
            &self.of.cell.to_le_bytes(),
            &self.of.asset.to_le_bytes(),
            &self.of.second.to_le_bytes(),
            &self.of.count.to_le_bytes(),
            &self.parties.to_le_bytes(),
            &self.sum.to_le_bytes(),
            &self.root.0,
        ])
    }

    /// Whether `notary` signed it and `proof` leads to it: this party is in
    /// it, with this much.
    ///
    /// # Errors
    ///
    /// Says which of the two is not so.
    pub fn verify(&self, notary: &VerifyingKey, proof: &Proof) -> Result<(), Unproven> {
        let signature = Signature::from_bytes(&self.signature);
        notary
            .verify_strict(&self.message().0, &signature)
            .map_err(|_| Unproven::Signature)?;
        let mut node = leaf(&self.of, &proof.part, &proof.salt);
        let (mut place, mut level) = (proof.place, self.parties);
        if place >= level {
            return Err(Unproven::Path);
        }
        let mut beside = proof.beside.iter();
        while level > 1 {
            // The last of an odd number goes up as it is.
            if place % 2 == 1 || place + 1 < level {
                let other = beside.next().ok_or(Unproven::Path)?;
                let pair = if place % 2 == 1 {
                    both(other, &node)
                } else {
                    both(&node, other)
                };
                node = pair.ok_or(Unproven::Path)?;
            }
            place /= 2;
            level = level.div_ceil(2);
        }
        let top = Node {
            sum: self.sum,
            hash: self.root,
        };
        if beside.next().is_none() && node == top {
            Ok(())
        } else {
            Err(Unproven::Path)
        }
    }
}

impl Notary {
    /// Adds up what everybody has and signs it, with a proof for each of
    /// them, in the sequence of `parts`. `secret` is what the salts are made
    /// from, and nobody else's to know.
    ///
    /// # Errors
    ///
    /// Says why there is no such total.
    pub fn total(
        &self,
        secret: &[u8; 32],
        of: Of,
        parts: &[Part],
    ) -> Result<(SignedTotal, Vec<Proof>), NoTotal> {
        let mut parties: Vec<u32> = parts.iter().map(|p| p.party).collect();
        parties.sort_unstable();
        if let Some(twice) = parties.windows(2).find(|w| w[0] == w[1]) {
            return Err(NoTotal::Twice(twice[0]));
        }
        let count = u32::try_from(parts.len()).map_err(|_| NoTotal::TooMuch)?;
        let mut leaves: Vec<(Digest, usize)> = Vec::with_capacity(parts.len());
        for (at, part) in parts.iter().enumerate() {
            let salt = Domain::TotalSalt.hash_parts(&[
                secret,
                &of.cell.to_le_bytes(),
                &of.asset.to_le_bytes(),
                &of.second.to_le_bytes(),
                &of.count.to_le_bytes(),
                &part.party.to_le_bytes(),
            ]);
            leaves.push((salt, at));
        }
        // In the order of their salts, which says nothing about who they are.
        leaves.sort_unstable();
        let mut level: Vec<Node> = leaves
            .iter()
            .map(|(salt, at)| leaf(&of, &parts[*at], &salt.0))
            .collect();
        let mut beside: Vec<Vec<Node>> = vec![Vec::new(); parts.len()];
        let mut places: Vec<usize> = (0..parts.len()).collect();
        while level.len() > 1 {
            for (place, beside) in places.iter_mut().zip(&mut beside) {
                beside.extend(level.get(*place ^ 1));
                *place /= 2;
            }
            let pairs = level.chunks(2).map(|pair| match pair {
                [left, right] => both(left, right),
                alone => alone.first().copied(),
            });
            level = pairs.collect::<Option<_>>().ok_or(NoTotal::TooMuch)?;
        }
        let top = level.first().ok_or(NoTotal::Nobody)?;
        let mut total = SignedTotal {
            of,
            parties: count,
            sum: top.sum,
            root: top.hash,
            signature: [0; 64],
        };
        total.signature = self.sign_digest(&total.message());
        let mut proofs: Vec<(usize, Proof)> = Vec::with_capacity(parts.len());
        for (place, ((salt, at), beside)) in (0..).zip(leaves.iter().zip(beside)) {
            let proof = Proof {
                part: parts[*at],
                salt: salt.0,
                place,
                beside,
            };
            proofs.push((*at, proof));
        }
        proofs.sort_unstable_by_key(|(at, _)| *at);
        Ok((total, proofs.into_iter().map(|(_, proof)| proof).collect()))
    }
}

impl fmt::Display for NoTotal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoTotal::Nobody => f.write_str("there is nobody to add up"),
            NoTotal::Twice(party) => write!(f, "party {party} is there twice"),
            NoTotal::TooMuch => f.write_str("it is more than can be counted"),
        }
    }
}

impl fmt::Display for Unproven {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Unproven::Signature => "the total is not signed by this notary",
            Unproven::Path => "this balance is not in the total",
        })
    }
}
