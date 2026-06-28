; Ruby: methods, classes, modules
;
; Node names per tree-sitter-ruby grammar:
;   - method             (method definitions)
;   - class              (class definitions)
;   - module             (module definitions)

(method
  name: (identifier) @name) @definition

(class
  name: (constant) @name) @definition

(module
  name: (constant) @name) @definition

(constant_assignment
  left: (constant) @name) @definition
