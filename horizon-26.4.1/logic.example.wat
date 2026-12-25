;; Double the peaceful heal below one quarter health. Leave mod callbacks in charge.
(module
  (func (export "heal") (param $base f64) (param $health f64) (param $max f64)
        (param $food f64) (param $tick f64) (result f64)
    (if (result f64) (f64.lt (local.get $health) (f64.mul (local.get $max) (f64.const 0.25)))
      (then (f64.min (f64.const 20) (f64.mul (local.get $base) (f64.const 2))))
      (else (local.get $base)))))
